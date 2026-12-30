//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。
//!
//! 状態を読む・変える操作は、どれも 1 つの依頼 ([`Request`]) にして `aoto-app` に渡す:
//! ファイルモードは `aoto_app::execute_on_file`、`--live` は起動中のアプリ (その中の `aoto_app::App::execute`)。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use aoto_app::{LibraryHome, SoundHome};
use aoto_core::{
    AssetRef, Catalog, ChainPlace, ClipParam, ClipRef, Command, DeviceRef, HostRef, MapTargetRef,
    MixParam, PadRef, ProjectView, RackRef, Revision, SceneRef, SongPosition, TrackRef,
};
use aoto_ipc::{
    Answer, AssetAnswer, AudioChange, BounceOrder, BounceWhat, BufferChoice, ChannelPair,
    DeviceChoice, DocumentId, Expected, ExportClip, ExportFormat, ExportOrder, ExportTail,
    ExportWhat, Failure, FileIdentity, HandGrip, ImportTarget, InputChange, InputChannels, Job,
    JobId, JobState, MidiExportOrder, MidiInputs, MidiOrder, MidiWhat, OutlinePart, PresetSeen,
    PreviewChange, RateChoice, RecordState, Request, Response, SeveralOrder, Shown, SliceBy,
    SliceOrder, SlotRef, SoundCursor, SoundQuery, SoundSeen, Spread, TakeFate,
};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Parser, Subcommand};

#[cfg(test)]
mod parity;

#[derive(Debug, Parser)]
#[command(
    name = "aoto",
    version,
    about = "aoto DAW command line",
    after_help = "TRACK / SCENE / NOTE は、1 始まりの番号 (show の並び順) か id:<n> (show の \"id\") で指す。\n\
        番号は並びが変わると別のものを指す。id は同じものを指し続け、消えたあとはエラーになる。\n\
        クリップを指す SCENE には clip:<n> (クリップの id) も書ける。\n\
        DEVICE は、トラックのチェーンの中の番号 (ノートのデバイス、音源、エフェクトの順) か id:<n>。\n\
        デバイスのパラメータの一覧と範囲は `aoto device-set-param --help` と、show の \"parameters\"。\n\n\
        show とコマンドの結果の \"cut_clips\" は、音が鳴りきる前に頭へ戻るオーディオクリップ (なければ、出ない)。\n\
        クリップを別のトラックへ移した・写した結果の \"dropped_envelopes\" は、先がそこになくて置いてきたエンベロープ。\n\
        デバイスがラックからいなくなった結果の \"dropped_macro_targets\" は、マクロが失った先 (undo で戻る)。\n\
        先のトラック・デバイス・センド・マクロを消した結果の \"dropped_mappings\" は、一緒に消えた MIDI の割り当てと、先の名前 (undo で戻る)。\n\
        ラックのチェーンを複製した結果の \"stayed_targets\" は、もとのチェーンに残ったエンベロープ・LFO の先・MIDI の割り当ての数。\n\
        --live の結果の \"driven\" は、鳴っているクリップのエンベロープが動かしている値。そのあいだは、つまみの値 (\"stored\")\n\
        を変えても聞こえず、クリップが止まるか替わると、つまみの値に戻る。\n\
        show とコマンドの結果の \"document\" は、文書の名前 (--expected-document に書ける)。\n\
        プロジェクトファイル (--project) の名前が表すのは、ファイルの場所だけ: その場所のファイルが別のプロジェクトに\n\
        置き換えられたことは、名前からは分からない (--live の名前は、新規・開くのたびに替わる)。\n\n\
        終了コード:\n  \
        0  通った。結果の JSON が標準出力に出る\n  \
        1  通らなかった。何も変わっていない。エラーの JSON が標準エラーに出る (7 だけは、変わっている)\n  \
        2  コマンドラインの書き方が違う。何も実行していない\n  \
        3  (--live) 結果が分からない (\"kind\":\"outcome_unknown\")。依頼は送ったが、応答が届く前に接続が切れ、\n     \
        尋ね直しても分からなかった。実行されたかもしれない。もう 1 度は実行していない。aoto --live show で確かめる\n  \
        4  (--live) もう実行してある (\"kind\":\"already_done\")。同じ依頼は前に実行済みで、今回は何も実行していない。\n     \
        標準エラーの \"succeeded\" が、そのとき通ったかどうか。通っていれば \"document\" \"revision\" \"sequence\" も出る\n  \
        5  競合 (\"kind\":\"conflict\")。ディスクのファイルが、読んだときの中身と違う (ほかの誰かが、そのあいだに保存した。\n     \
        保存先にもうファイルがある。取り戻そうとした作業が、いまのファイルのものではない)。何も変わっていない。\n     \
        それでも進めるなら、保存は、エラーの JSON の \"found\" (そのときディスクにあった版の指紋) を確かめて\n     \
        save --overwrite sha256:<found の sha256>:<found の bytes> (エラーの文に、そのまま書ける形で出る)。\n     \
        ファイルがいまもその版のときだけ置き換える。取り戻すのは recover --force\n  \
        6  待ちきれなかった (\"kind\":\"locked\")。ほかの aoto が同じファイルを書き換えている最中で、10 秒待っても終わらなかった。\n     \
        何も変わっていない。もう 1 度実行する\n  \
        7  実行されたが、ディスクへの書き出しを確かめられなかった (\"kind\":\"not_durable\")。**コマンドは実行されている**:\n     \
        ファイルは新しい中身に置き換わっている (前の起動の作業を捨てたなら、もう消えている)。電源が切れると、元に戻るかもしれない。\n     \
        同じコマンドをもう 1 度実行しない (編集なら、2 度当たる)。show で確かめる。--live save なら、もう 1 度保存すれば書き出しをやり直す。\n     \
        take-discard なら、テイクはもう使えない。もう 1 度実行すると、片づけが続く\n  \
        8  (--live) 仕事をやめた (\"kind\":\"cancelled\")。頼まれてやめたほか、別のプロジェクトに替わった・別の場所に保存した・\n     \
        アプリを終えたとき・始まる前に終えられた録音。何も変わっておらず、書きかけも残っていない\n  \
        9  (--live) 別の仕事が進んでいるので、始めなかった (\"kind\":\"job_running\")。何も変わっていない。待つか、job-cancel でやめる\n\n\
        音声ファイルの中身を読み書きするコマンド (asset-*、音声ファイルを持っていく save と recover) は、起動中のアプリでは\n\
        仕事になる: アプリは、そのあいだもほかのコマンドに答える。コマンドは、仕事が終わるまで待ってから、結果と終了コードを返す。\n\
        途中で止めても (Ctrl-C)、仕事は進む。様子は --live show の \"job\"、やめるのは --live job-cancel。\n\
        端末では、始まった仕事の名前が標準エラーに 1 行出る。あとから結果を読むのは --live job-status <JOB>\n\n\
        同じプロジェクトファイルを同時に書き換える aoto は、1 つずつ順に進む (あとの aoto は、先の aoto が保存した中身を読む)。\n\
        だから、同時に実行した編集はどれも消えない。見ていた状態にだけ当てたいときは --expected-revision を付ける。\n\
        起動中のアプリの保存 (--live save) は、開いたあとでファイルが変わっていたら、上書きせずに終了コード 5 で断る"
)]
struct Cli {
    /// プロジェクトファイル (なければ空のプロジェクトとして作成)
    #[arg(long, global = true, default_value = "project.aoto")]
    project: PathBuf,
    /// プロジェクトファイルではなく、起動中の aoto アプリに対して実行する
    #[arg(long, global = true, conflicts_with = "project")]
    live: bool,
    /// プロジェクトがこの revision (show の "revision") のときだけコマンドを実行する。違えば何も変えずに失敗する
    #[arg(long, global = true, value_name = "REVISION")]
    expected_revision: Option<Revision>,
    /// 文書がこれ (show の "document") のときだけコマンドを実行する。違えば何も変えずに失敗する。
    /// 起動中のアプリの文書は、新規・開くのたびに替わる。--expected-revision と一緒に書くと、
    /// 見ていたのと同じ文書の同じ状態にだけ当たる (new / open / save にも書ける)
    #[arg(long, global = true, value_name = "DOCUMENT")]
    expected_document: Option<DocumentId>,
    /// この編集を、KEY という名前のジェスチャーの一部にする。同じ KEY で続けた、同じものの値の書き換え
    /// (つまみを少しずつ動かすなど。batch なら、同じデバイスの同じパラメータの組) は、Undo 1 回でまとめて戻る。ジェスチャーは、ほかの編集か Undo / Redo か、アプリの保存 (--live save) で終わる
    #[arg(long, global = true, value_name = "KEY")]
    gesture: Option<String>,
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, PartialEq, Clone, Copy, clap::ValueEnum)]
enum Encoding {
    F32,
    I24,
    I16,
}

/// `midi-learn` の相手 (`off` なら `None`)。
#[derive(Debug, PartialEq, Clone, Copy)]
struct Learn(Option<MapTargetRef>);

impl std::str::FromStr for Learn {
    type Err = <MapTargetRef as std::str::FromStr>::Err;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "off" {
            return Ok(Self(None));
        }
        text.parse().map(|target| Self(Some(target)))
    }
}

/// 録音とテイク。[`Action`] と別の型なのは、clap が作る関数を分けて、最適化していないビルドで使うスタックを抑えるため。
#[derive(Debug, PartialEq, Subcommand)]
enum TakeAction {
    /// (--live のみ) 入力の録音を始める。**マイクを開く** (初めてのとき、macOS が、使ってよいかを尋ねる。答えるまで待つ)。
    /// 録る先は、録音の対象にした (track-set-arm) オーディオトラックの、空のスロット。使う入力は audio-set --input。
    /// 曲は動かさない: 止まっていれば、動き出したところから録る (`aoto --live transport-start` など)。動いていれば、
    /// 次の起動の境界から。パンチを入れていれば、その窓だけ。入力が届き始めたら終わる (show の "recording" に、いまの状態)。届かずに終わったら、理由を言って失敗する
    RecordStart {
        /// 録音するオーディオトラック (番号か id:<n>)
        track: TrackRef,
        /// クリップを置くシーン (番号か id:<n>)
        scene: SceneRef,
    },
    /// (--live のみ) 録音を終える。動いている曲では、次の起動の境界まで録る。クリップになる (か、ならずにテイクとして残る)
    /// まで待って、結果を書き出す: "take" の "fate" が placed (クリップになった)・kept (テイクだけが残った。"why" に理由)・
    /// nothing (何も録らなかった)。テイクの名前を書けば、終えるのはその録音だけ (もう終わって、別の録音が進んでいたら断る)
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
    },
    /// (--live のみ) テイクを捨てる。**音がディスクから消え、戻せない** (もうクリップになった音は、別に写してあるので残る)
    TakeDiscard {
        /// テイクの名前 (take-list の "take")
        take: String,
    },
}

/// プリセット (利用者のライブラリ)。別の型なのは、[`TakeAction`] と同じ理由。
#[derive(Debug, PartialEq, Subcommand)]
enum PresetAction {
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

/// 音のフォルダ。別の型なのは、[`TakeAction`] と同じ理由。
#[derive(Debug, PartialEq, Subcommand)]
enum SoundAction {
    /// 音を探すフォルダと、索引の状態を "sounds" に並べる。フォルダごとの "found" に、見つけた数と、索引に入れなかったものの理由と数
    /// ("`left_out`")。フォルダは見ない: どれも、最後に sound-scan したときのこと
    #[command(name = "sound-folders")]
    Folders,
    /// 音を探すフォルダを足す (アプリと CLI で同じ設定)。フォルダの中は、読むだけで、何も変えない。足しただけでは調べないので、
    /// 続けて sound-scan する。ほかのフォルダと入れ子になるものは断る
    #[command(name = "sound-folder-add")]
    FolderAdd {
        /// フォルダ
        path: PathBuf,
    },
    /// 音を探すフォルダから外す。フォルダの中のものには触らない
    #[command(name = "sound-folder-remove")]
    FolderRemove {
        /// フォルダ (sound-folders の "path")
        path: PathBuf,
    },
    /// 音のフォルダをすべて調べて、索引を作り直す。前と同じに見えるファイルは開かない ("opened" が、開いた数)。リンク・隠しファイル・
    /// パッケージ・手元にない iCloud のファイル・中にある別のボリュームは調べず、数だけを言う。途中でやめても、前の索引が残る。
    /// --live では、ほかの仕事と並んで進む (show の "scan"。やめるのは job-cancel <id>)
    #[command(name = "sound-scan")]
    Scan,
    /// 索引から音を探して、"sounds" の "page" に名前の順で並べる。"matched" が全部の数。続きがあれば "next" が出るので、同じ探し方に
    /// --after を付けて頼む。あいだに索引・フォルダ・探し方が変わっていたら断る。取り込むなら、"path" と "seen" を
    /// asset-import に渡す
    #[command(name = "sound-search")]
    Search {
        /// 言葉。フォルダと名前のどこかに、どれも含むもの (大文字と小文字は区別しない)。省くと、すべて
        words: Vec<String>,
        /// 長さの下限 (秒)
        #[arg(long, value_name = "SECONDS", allow_hyphen_values = true, value_parser = seconds)]
        min_seconds: Option<f64>,
        /// 長さの上限 (秒)
        #[arg(long, value_name = "SECONDS", allow_hyphen_values = true, value_parser = seconds)]
        max_seconds: Option<f64>,
        /// サンプリングレート (Hz)
        #[arg(long, value_name = "HZ")]
        sample_rate: Option<u32>,
        /// チャンネル数
        #[arg(long, value_name = "N")]
        channels: Option<u16>,
        /// 1 ページの数 (1〜500。省くと 100)
        #[arg(long, value_name = "N")]
        limit: Option<u32>,
        /// 前のページの "next"
        #[arg(long, value_name = "NEXT", allow_hyphen_values = true)]
        after: Option<SoundCursor>,
    },
    /// 見つけた音の、波形の絵を "sounds" の "outline" に出す: "points" に、長さを等分した区間ごとの [最小, 最大] (フルスケールが 1000)。
    /// 取り込まなくてよく、音のファイルは読むだけ。初めての音は終わりまで読み、作った絵はアプリの場所に控える (控えられなければ
    /// "`not_kept`" に理由)。--live では、ほかの仕事と並んで進む。答えるのは、いつも最後の頼み:
    /// 新しいものが来たら、前のものは終わる ("kind":"replaced"。音に悪いところはない)。ディスクが答えなければ、待たずに終わる ("`not_answering`")。
    /// アプリが結果を覚えているのは、最後の 16 個。次に尋ねるまでにそれより多くの頼みが続くと、分からないまま終わる
    /// ("`outcome_unknown`"、終了コード 3)。読むだけで何も変えないので、もう 1 度頼んでよい
    #[command(name = "sound-outline")]
    Outline {
        /// 音 (sound-search の "path")
        path: PathBuf,
        /// その音のしるし (sound-search の "seen")。いまのファイルが違えば、断る
        #[arg(long, value_name = "SEEN")]
        seen: SoundSeen,
    },
    /// (--live のみ) 取り込んでいない音を鳴らす (試し聞き)。**起動中のアプリが、スピーカーから音を出す**。聞かずに確かめるなら sound-outline。
    /// 答えは待たせずに返る ("audible":true と、大きさ "status" の "preview" の "settings")。どうなったかは audio-status の "preview" の
    /// "sound" ("state" が reading・playing・ended・`too_loud`・failed、ピーク "`peak_db`"、0 dBFS を超えた値の数 "`samples_over_0db`"、途切れた回数 "gaps")。プロジェクトは変わらず、
    /// 書き出しにも録音にも入らない。前の音は止まり、鳴るのは最後に頼んだものだけ。sound-stop・transport-stop・録音の開始・別の
    /// プロジェクトを開くことでも止まる。録音しているあいだと、出力が動いていないときは、断る
    #[command(name = "sound-play")]
    Play {
        /// 音 (.wav)
        path: PathBuf,
        /// その音のしるし (sound-search の "seen")。いまのファイルが違えば、鳴らさない
        #[arg(long, value_name = "SEEN")]
        seen: Option<SoundSeen>,
        /// 0 dBFS を超えて出るところがあっても、止めずに、そのままの大きさで鳴らす。省くと、超える手前で止める (`too_loud`)
        #[arg(long)]
        over: bool,
    },
    /// (--live のみ) 試し聞きを止める。鳴っていなくても通る
    #[command(name = "sound-stop")]
    Stop,
    /// (--live のみ) 試し聞きの設定を変える。鳴っている音にも、すぐに効く。設定はアプリの設定ファイルに残り、プロジェクトにも Undo にも入らない
    #[command(name = "sound-play-set")]
    PlaySet {
        /// 大きさ (dB。-70〜0。はじめは -12)。ファイルの大きさはそろえず、これを掛けるだけ
        #[arg(long, value_name = "DB", allow_negative_numbers = true)]
        level: Option<i32>,
        /// 画面で音を選んだら鳴らす (true)・鳴らさない (false。はじめはこちら)
        #[arg(long, value_name = "BOOL")]
        on_choosing: Option<bool>,
    },
}

/// 文書と音声ファイル、その中身を読むこと、それが仕事になったもの。
#[derive(Debug, PartialEq, Subcommand)]
enum FileAction {
    /// (--live のみ) 起動中のアプリを空のプロジェクトにする。保存していない変更は捨てる
    New,
    /// (--live のみ) 起動中のアプリでプロジェクトファイルを開く。保存していない変更は捨てる
    Open {
        /// 開く .aoto
        path: PathBuf,
    },
    /// (--live のみ) 起動中のアプリのプロジェクトを保存する。開いたあとでファイルが変わっていたら
    /// (ほかの aoto が保存した)、別の場所への保存ならそこにもうファイルがあったら、何も書かずに断る (終了コード 5)
    Save {
        /// 保存先の .aoto。省略すると、いま開いているファイルに上書きする
        path: Option<PathBuf>,
        /// それでも上書きする: ディスクのファイルが、この指紋の版のときだけ置き換える (違えば、また終了コード 5)。
        /// 指紋は、断られたときのエラーの "found" と、エラーの文にある (sha256:<16 進 64 桁>:<バイト数>)
        #[arg(long, value_name = "IDENTITY")]
        overwrite: Option<FileIdentity>,
    },
    /// (--live のみ) 前の起動が残した、保存していない作業を取り戻して、いまの文書にする
    /// (いまの文書の保存していない変更は捨てる)。JOURNAL は、aoto --live show の "recovery" にある "journal"。
    /// 演奏を曲に録っている途中で落ちていたら、落ちる少し前までの演奏も曲に並べ (Undo 1 回で戻る)、"recovered" の
    /// "performance" に、置いた数か、並べられなかった理由を返す
    Recover {
        /// 取り戻す作業の名前 (show の "recovery" の "journal")
        journal: DocumentId,
        /// その作業のあとでファイルが変わっていても取り戻す (付けなければ、終了コード 5 で断る)
        #[arg(long)]
        force: bool,
    },
    /// (--live のみ) 前の起動が残した、保存していない作業を捨てる
    RecoveryDiscard {
        /// 捨てる作業の名前 (show の "recovery" の "journal")
        journal: DocumentId,
    },
    /// (--live のみ) 起動中のアプリを終える (窓を閉じるのと同じ)。保存していない変更があれば、何も変えずに断る
    /// (先に --live save するか、--discard を付ける)
    Quit {
        /// 保存していない変更を捨てて終える
        #[arg(long)]
        discard: bool,
    },
    /// 音声ファイル (WAV: 16 / 24 / 32 bit 整数、32 bit 浮動小数) を取り込む。確かめて、プロジェクトの隣のフォルダ
    /// (<ファイル名>.assets) に写し終えてから、参照を足す。もとのファイルは変えない。Undo で戻るのは参照だけ (ファイルは残る)
    ///
    /// --track・--new-track・--sampler・--drums を付けると、取り込んだ音をそこに入れる。Undo 1 回で、参照も、入れたものも戻る
    #[command(group(clap::ArgGroup::new("place").args(["track", "new_track"])))]
    #[command(group(clap::ArgGroup::new("hit").args(["pad", "note"])))]
    AssetImport {
        /// 取り込む .wav
        path: PathBuf,
        /// 取り込んだ音を鳴らすクリップを置く、オーディオトラック (番号か id:<n>)。そのシーンのスロットが空でなければ断る
        #[arg(long, requires = "scene")]
        track: Option<TrackRef>,
        /// クリップを置くシーン (番号か id:<n>)
        #[arg(long, requires = "place")]
        scene: Option<SceneRef>,
        /// オーディオトラックをいちばん後ろに足して、--scene のところにクリップを置く。トラックの名前は、拡張子を除いたファイルの名前
        #[arg(long, requires = "scene")]
        new_track: bool,
        /// このトラック (番号か id:<n>) のサンプラーの音にする。トラックの音源はサンプラーに替わり、前に選んでいた音も替わる
        /// (Undo で、音源も前の音も戻る)。写しているあいだに、音か音源を選び直したら、そちらを残して、何も取り込まない
        #[arg(long, value_name = "TRACK", conflicts_with_all = ["place", "scene"])]
        sampler: Option<TrackRef>,
        /// このトラック (番号か id:<n>) のドラムのパッドの音にする。どのパッドかは、--pad か --note
        #[arg(long, value_name = "TRACK", requires = "hit", conflicts_with_all = ["place", "scene", "sampler"])]
        drums: Option<TrackRef>,
        /// このパッド (番号か id:<n>) の音にする。前の音は替わる
        #[arg(long, requires = "drums")]
        pad: Option<PadRef>,
        /// このノート (0 から 127) で鳴るパッドを足す。トラックの音源はドラムに替わる (Undo で、音源も戻る)
        #[arg(long, requires = "drums")]
        note: Option<u8>,
        /// PATH が sound-search で見つけた音のときの、そのしるし ("seen")。なくなっていたり、もう別のものになっていれば、断る
        #[arg(long, value_name = "SEEN")]
        seen: Option<SoundSeen>,
    },
    /// いくつもの音声ファイル (.wav) を、1 つの編集で取り込む。Undo 1 回で全部戻る
    ///
    /// 1 つでも取り込めなければ、何も変えずに断り、取り込めないファイルをすべて言う。行き先を付けなければ、取り込むだけ。
    /// もうあるものは替えない: 埋まっているスロットやノートは飛ばして、次の空きに入れる。空きが足りなければ断る。
    /// 1 度に 64 個まで。結果は JSON の `imported_together` (FILE の順)
    AssetsImport {
        /// 取り込む .wav (入れる順)
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// このオーディオトラック (番号か id:<n>) の、--scene から下の空のスロットに、クリップを置く
        #[arg(long, requires = "scene")]
        track: Option<TrackRef>,
        /// はじめのシーン (番号か id:<n>)
        #[arg(long, requires = "track")]
        scene: Option<SceneRef>,
        /// このトラック (番号か id:<n>) に、--note から上の空いているノートのパッドを足す。音源はドラムに替わる
        #[arg(long, value_name = "TRACK", requires = "note", conflicts_with_all = ["track", "scene"])]
        drums: Option<TrackRef>,
        /// はじめのノート (0 から 127)
        #[arg(long, requires = "drums")]
        note: Option<u8>,
    },
    /// 音声ファイルを取り込み、切れ目で分けて、ドラムのパッドと、もとと同じに鳴らすノートにする。パッドになる音が、1 度で揃う
    ///
    /// いちばん後ろにドラムのトラックを足し、SCENE にクリップを置く。asset-import --new-track のあとの clip-slice と同じ結果で、オーディオトラックは
    /// 作らない (だから、二重に鳴らない)。Undo 1 回で全部戻る。同じ中身の音がもうプロジェクトにあれば、それを使う。
    ///
    /// 切れ目は、何も付けなければ打音の頭。取り込みながら見つけるので、アプリが動いていなくても切れる。--at を選ぶための切れ目を先に見るなら、
    /// asset-import --new-track と clip-slice --dry-run。
    ///
    /// ノートは、取り込み終えたときのプロジェクトのテンポで置く (show の "tempo")。伸び縮みはさせない: 違うテンポで録ったループも、もとの速さのまま
    /// 鳴り、拍には合わない。もとのテンポが分かっていれば、先に tempo-set する。
    ///
    /// 結果は JSON の "imported" (足したトラックと、スライスの数の `slices`)。断るもの: 打音が 1 つだけの音 (1 枚のパッドにするなら
    /// asset-import --drums)、64 枚を超える切り方。どの場合も、何も取り込まない
    SoundSlice {
        /// 取り込む .wav
        path: PathBuf,
        /// クリップを置くシーン (番号か id:<n>)
        scene: SceneRef,
        /// 音の頭から、この拍ごとに切る (1/64 以上。例: 0.5)
        #[arg(long, value_name = "BEATS", conflicts_with = "at")]
        grid: Option<f64>,
        /// 音声ファイルのこのフレームで切る (いくつでも書ける)
        #[arg(long, value_name = "FRAME")]
        at: Vec<u64>,
        /// PATH が sound-search で見つけた音のときの、そのしるし ("seen")。なくなっていたり、もう別のものになっていれば、断る
        #[arg(long, value_name = "SEEN")]
        seen: Option<SoundSeen>,
    },
    /// なくなった・書き換えられた音声ファイルを、PATH のファイルから戻す。中身が同じファイルだけを受け付ける
    AssetLocate {
        /// アセットの番号 (1 始まり、show の "assets" の順) か id:<n>
        asset: AssetRef,
        /// 戻すファイル
        path: PathBuf,
        /// 中身が違っていても、このファイルに替える (参照が変わる。Undo できる)
        #[arg(long)]
        replace: bool,
    },
    /// 音声ファイルの中身をすべて読んで、取り込んだときと同じかを確かめる (答えの `asset_report` の "verified")。何も変えない。
    /// show が見るのは、あるかと長さまで。こちらは、ファイルの大きさの合計に比例する時間がかかる
    AssetVerify,
    /// 足りない音声ファイルを、見つかったフォルダ (前の <ファイル名>.assets) から写す。中身が同じものだけを写し、
    /// 参照は変わらない。プロジェクトファイルの名前だけを変えた・ファイルだけを写したときに使う
    AssetCollect {
        /// 音声ファイルが入っているフォルダ
        folder: PathBuf,
    },
    /// (--live のみ) どこからも使われていない音声ファイルを `asset_report` に並べる。中身まで読んで確かめる。何も変えない
    AssetUnused,
    /// (--live のみ) asset-unused が並べるファイルを、消さずに隔離する (アセットのフォルダの中の quarantine-<日付>)。
    /// asset-restore で戻せる。隔離して 30 日たったものは、使われていないと確かめ直してから消す。
    /// 何が使われているかを言い切れなければ (ほかの aoto が同じ曲を開いている、読めない記録がある、など)、何も変えずに断る
    AssetPurge,
    /// (--live のみ) サンプラーかオーディオクリップが使っている音の、波形の絵を JSON で表示する。`sample_outline` の "points" に、長さを等分した
    /// 区間 (多くても 1024 個) ごとの [最小, 最大]。フルスケールが 1000。"onsets" に、打音の頭のフレーム (ワープが頭をそのまま残すところ。
    /// 頭のほうから 4096 個まで)、`onsets_left_out` に、入りきらなかった数。--start と --end で、範囲を決めて細かく見られる (打音も、その範囲のもの)。読み込めていない音 (show の "samples" が ready でない)
    /// なら断る。何も変えない
    SampleOutline {
        /// アセットの番号 (1 始まり、show の "assets" の順) か id:<n>
        asset: AssetRef,
        /// この範囲だけを描く: はじまり (ファイルのフレーム)
        #[arg(long, requires = "end")]
        start: Option<u64>,
        /// 範囲の終わり (そのフレームは入らない)。音の終わりを超えたぶんは、捨てる
        #[arg(long, requires = "start")]
        end: Option<u64>,
        /// 範囲を描く点の数 (4096 まで。書かなければ 1024)。範囲がこれより短ければ、1 フレームに 1 点
        #[arg(long, requires = "start")]
        points: Option<u16>,
    },
    /// クリップ 1 つの中身 (ノートか音、エンベロープ、起動の設定) を、`clip_detail` に表示する。何も変えない
    ClipDetail {
        /// トラックの番号 (1 始まり) か id:<n>
        track: TrackRef,
        /// シーンの番号 (1 始まり) か id:<n>、または clip:<n>
        scene: ClipRef,
    },
    /// 曲の時間に沿った線 1 つの点の全部を、`line_detail` に表示する。何も変えない
    LineDetail {
        /// トラックの番号 (1 始まり) か id:<n>。マスターは master
        track: HostRef,
        /// 何を動かす線か (envelope-set と同じ書き方)
        target: aoto_core::EnvelopeTargetRef,
    },
    /// (--live のみ) 進んでいる仕事 (音声ファイルの取り込みなど) か、最近終わった仕事の結果を見る。何も変えない。
    /// 終わっていれば、その仕事を始めたコマンドと同じ結果と終了コードになる。その結果がどの文書の、どの状態のものかは
    /// `result_of` (ほかの項目は、いま開いている文書のもの)
    JobStatus {
        /// 仕事の名前 (show の "job" の "id")
        job: JobId,
    },
    /// (--live のみ) 進んでいる仕事をやめる。書きかけは片付き、プロジェクトも保存先も変わらない
    JobCancel {
        /// この仕事のときだけやめる。省くと、show の "job"。並んで進むもの ("scan" と "read") は、名前を書いたときだけやめる
        job: Option<JobId>,
    },
    /// (--live のみ) 隔離した音声ファイルを、もとの場所に戻す
    AssetRestore {
        /// 隔離のフォルダの名前 (asset-unused の "quarantine" に出る)。省くと、すべて
        folder: Option<String>,
    },
}

/// 音声と MIDI の入出力。録ったテイク、プリセット、見つけた音も、ここに並ぶ。
#[derive(Debug, PartialEq, Subcommand)]
enum AudioAction {
    /// (--live のみ) 音声の状態を JSON で表示する: いまのデバイス・サンプルレート・バッファ・チャンネル数・左右を出している組、
    /// 動いているか ("state": running / stopped / failed と "reason")、間に合わなかった回数 ("xruns")、最近起きたこと ("events")
    AudioStatus,
    /// (--live のみ) 出力デバイスの一覧と、それぞれで選べるサンプルレート・バッファの大きさを JSON で表示する
    AudioDevices,
    /// (--live のみ) いま出ている音の大きさを JSON で表示する。"meters" に、トラックごと (音量・パン・ミュートのあと) と
    /// マスター (最後の出力) の、直近 0.4 秒のピークと RMS (dBFS、[左, 右]。無音は null)、0 dB を超えたサンプルの数、
    /// 数でない値になったサンプルの数 (0 でなければ、エンジンの誤り)。
    /// "loudness" は、マスターの聞こえる大きさ (リミッターのあと、メトロノームの前。LUFS、測れなければ null): 直近 0.4 秒の
    /// "`momentary_lufs`"、直近 3 秒の "`short_term_lufs`"、再生を始めてからの全体の "`integrated_lufs`" と、そのあいだの、サンプルの
    /// あいだまで見たピーク "`true_peak_db`" (dBTP)。"`missing_ms`" が 0 でなければ、測れなかったところがあり、全体の値は途中のもの。
    /// 読むだけで、音もメーターも変えない (何度読んでも、ピークは消えない)
    Meters,
    /// (--live のみ) マスターの全体の大きさ (`integrated_lufs`) とピーク (`true_peak_db`) を、ここから測り直す。音は変わらない。
    /// 再生を始めたときは、ひとりでに測り直す (ループの折り返しと頭出しでは、測り直さない)
    MeterReset,
    /// (--live のみ) 音声の設定を変える。書いた項目だけが変わる。デバイスが受け付けない組み合わせは、何も変えずに断る
    /// (動いていた音は、止まらない)。設定はアプリの設定ファイルに残り、プロジェクトにも Undo にも入らない
    AudioSet {
        /// 出力デバイス。`default` (システムの既定の出力についていく) か、audio-devices の "id" (そのデバイスに固定する)
        #[arg(long, value_name = "DEVICE")]
        device: Option<DeviceChoice>,
        /// サンプルレート (Hz)。`default` なら、デバイスのいまのレート
        #[arg(long, value_name = "HZ")]
        sample_rate: Option<RateChoice>,
        /// バッファの大きさ (フレーム数)。`default` なら、デバイスの既定
        #[arg(long, value_name = "FRAMES")]
        buffer: Option<BufferChoice>,
        /// 左右を出す出力チャンネルの組。`1/2`、`3/4`、`5/6` … (audio-devices の "channels" までの、奇数とその次)。
        /// ほかのチャンネルは無音になる。いま使っている組は、audio-status の "stream" の "pair" (モノラルなら null)
        #[arg(long, value_name = "PAIR")]
        channels: Option<ChannelPair>,
        /// 録音に使う入力デバイス。`default` (録音を始めるときの、システムの既定の入力) か、audio-devices の "inputs" の "id"。
        /// 入力の 3 つは、出している音を止めずに変わり、次の録音から効く
        #[arg(long, value_name = "DEVICE")]
        input: Option<DeviceChoice>,
        /// 録音する入力チャンネル。1 つ (`1`、`2` …: モノラル) か、隣り合う 2 つ (`1/2`、`3/4` …: ステレオ)
        #[arg(long, value_name = "INPUTS")]
        input_channels: Option<InputChannels>,
        /// 録った音の位置の、手での直し (入力のフレーム数。±48000 まで)。正なら、録った音をそのぶん前に出す
        #[arg(long, value_name = "FRAMES", allow_hyphen_values = true)]
        record_offset: Option<i32>,
    },
    #[command(flatten)]
    Take(TakeAction),
    #[command(flatten)]
    Preset(PresetAction),
    #[command(flatten)]
    Sound(SoundAction),
    /// (--live のみ) 音声の流れを、いまの設定で開き直す
    AudioRestart,
    /// (--live のみ) MIDI の入力の状態を JSON で表示する。"midi" に、つながっている入力 ("ports": "id"、名前、使っているか、
    /// 届いたメッセージの数と最後の 1 つ) と、選んである入力 ("inputs")。
    /// 弾いた音が鳴るのは、録音の対象にしたトラック (track-set-arm)。何も変えない
    MidiStatus,
    /// (--live のみ) 使う MIDI の入力を選ぶ。設定はアプリの設定ファイルに残り、プロジェクトにも Undo にも入らない
    MidiSet {
        /// `all` (すべて。あとからつないだものも)、`none` (使わない)、midi-status の "id" の並び
        #[arg(required = true, value_name = "INPUT")]
        inputs: Vec<String>,
    },
    /// (--live のみ) MIDI のバイト列を、鍵盤から届いたのと同じ道で流す。**起動中のアプリが、スピーカーから音を出す**
    /// (録音の対象にしたトラックで。離すメッセージを送るまで鳴り続ける): `aoto --live midi-send 90 3C 64` で発音、
    /// `aoto --live midi-send 80 3C 00` で消音、`aoto --live midi-send B0 7B 00` ですべて離す。
    /// 使えるのは 8n (消音)、9n (発音)、Bn (コントロールチェンジ)、En (ピッチベンド)。発音と消音を 1 度に送ると、音は出ない
    MidiSend {
        /// 16 進 2 桁のバイト (1〜256 個)
        #[arg(value_name = "HEX", value_parser = hex_byte)]
        bytes: Vec<u8>,
    },
    /// (--live のみ) 入力の音を、起動中のアプリのスピーカーで聞き始める (true)・やめる (false)。**マイクを開き、音を出す**。聞こえるのは、
    /// track-set-monitor で選んであるトラックだけ。アプリを終えるか、別のプロジェクトを開くと終わり、ファイルには残らない。
    /// マイクとスピーカーが近いと、音が回って大きく鳴る (ハウリング): ヘッドホンで聞く。
    /// どうなったかは audio-status の "monitoring" ("state"、`"latency_ms"`、途切れた回数 "underruns"、捨てた回数 "overruns")
    MonitorListen {
        #[arg(action = clap::ArgAction::Set)]
        listening: bool,
        /// 聞き始めるときに要る: audio-status の "monitoring" の "turn"。--expected-document (show の "document") も要る。
        /// どちらかがいまと違えば、断る (遅れて届いた依頼で、マイクの音を出さない)。やめるときは要らない
        #[arg(long, value_name = "N")]
        turn: Option<u32>,
    },
    /// (--live のみ) 次に動かしたつまみ・パッドを、TARGET に割り当てる (mapping-add として足される。Undo できる)。
    /// 待っているあいだは midi-status の "learning" に TARGET が出る。機器がなくても、midi-send で覚えさせられる:
    /// `aoto --live midi-learn master_volume` のあと `aoto --live midi-send B0 07 40` で、どの入力の 1/cc/7 でも動く割り当てになる
    MidiLearn {
        /// 割り当てる先 (書き方は mapping-add --help) か、`off` (待つのをやめる)
        #[arg(value_name = "TARGET")]
        target: Learn,
        /// この番号の待ち (midi-status の "learns") が続いているときだけ。別の誰かが待ち始めていたら、何も変えない
        #[arg(long, value_name = "NUMBER")]
        only: Option<u32>,
    },
    /// (--live のみ) ドラムのパッドを 1 度鳴らす。**起動中のアプリが、スピーカーから音を出す**。何も変えず、クリップにも録っているノートにも入らない。
    /// 名指したパッドが、トラックの加工と音量を通って鳴る: 録音の対象でなくても、曲が止まっていてもよく、ノートのデバイス (コードなど) は通らない。
    /// 同じパッドと、同じグループの鳴っている音は止まる。押さえているあいだだけ鳴るパッドは、250 ms で離す。
    /// ミュートしたパッドと、音がない (読み込めていない) パッドは断る
    PadPlay {
        /// トラック (番号か id:<n>)
        track: TrackRef,
        /// パッド (番号か id:<n>。一覧は show の tracks の pads)
        pad: PadRef,
        /// 強さ (1 から 127)
        #[arg(long, value_name = "N", default_value_t = 100)]
        velocity: u8,
    },
    /// (--live のみ) オーディオクリップの音の一部を聞く (切る前のスライス)。**起動中のアプリが、スピーカーから音を出す**。何も変えない。
    /// 音声ファイルのままの音 (もとの高さと速さ) が、試し聞きの大きさ (sound-play-set) で鳴る: クリップの音量・高さ・ワープも、
    /// トラックの加工も通らない。音を読み込んでいなくても鳴る。止めるのは sound-stop。フレームは clip-slice --dry-run の答えのもの
    ClipHear {
        /// トラック (番号か id:<n>)
        track: TrackRef,
        /// クリップのシーン (番号か id:<n>)
        scene: SceneRef,
        /// 音声ファイルの、このフレームから
        #[arg(long, value_name = "FRAME")]
        start: u64,
        /// このフレームの手前まで
        #[arg(long, value_name = "FRAME")]
        end: u64,
        /// 0 dBFS を超えるところがあっても、止めずに鳴らす
        #[arg(long)]
        over: bool,
    },
}

/// サブコマンドのすべて。clap は enum 1 つを 1 つの関数で組み立て、最適化しないビルドでは、その枠が variant と引数の数だけ大きくなるので、
/// 組に分けてある (`the_whole_cli_is_built_and_read_in_a_small_stack`)。並びは `--help` の並び。
#[derive(Debug, PartialEq, Subcommand)]
enum Action {
    /// 現在のプロジェクトを JSON で表示する (状態は変えない)
    Show,
    /// クリップか曲を、頭 (拍 0) から WAV (ステレオ) に書き出し、音量の要約を JSON で返す。
    /// 起動中のアプリの再生位置 (頭出し・停止) は、書き出しに影響しない。
    /// 何を鳴らすかは --scene / --clip か --song で指す (プロジェクトファイルは、何が鳴っているかを持たない)。
    /// --live で --scene も --clip も付けなければ、起動中のアプリで起動してあるクリップを書き出す。アプリで曲を鳴らしているトラックは
    /// 無音になる (曲を書き出すのは --song)。
    /// JSON の `lufs` (聞こえる大きさ)・`loudness_range` (その幅、LU)・`true_peak_db` (サンプルのあいだまで見たピーク、dBTP) は、ファイルに入れた
    /// 全部 (頭の無音も余韻も) の、丸める前の値。短すぎるか無音なら null
    Render {
        /// 出力先の .wav
        out: PathBuf,
        /// このシーンの行を鳴らす (scene-launch と同じ。その行にクリップがないトラックは鳴らない)
        #[arg(long, value_name = "SCENE")]
        scene: Option<SceneRef>,
        /// このクリップを鳴らす (clip-launch と同じ)。何度でも書ける。--scene のあとに適用する
        #[arg(long, num_args = 2, value_names = ["TRACK", "SCENE"], action = clap::ArgAction::Append)]
        clip: Vec<String>,
        /// 曲 (すべてのトラックの、arrange-add で置いた配置) を、頭から最後の配置の終わりまで鳴らす。
        /// スロットのクリップと、トランスポートのループは入らない
        #[arg(long, conflicts_with_all = ["scene", "clip", "bars", "seed"])]
        song: bool,
        /// (--song のみ) 書き出し始める位置 (拍か、小節:拍)。頭から鳴らして切り出すので、全部を書き出して切ったものと同じ音になる
        // `requires` だけでは足りない: clap は、`--song` と両立しないものがあると、`--song` がなくても通す。
        #[arg(long, value_name = "POSITION", requires = "song",
              conflicts_with_all = ["scene", "clip", "bars", "seed"])]
        from: Option<SongPosition>,
        /// (--song のみ) 書き出し終える位置 (拍か、小節:拍)。そこで始まるものは入らない。省くと、最後の配置の終わり
        #[arg(long, value_name = "POSITION", requires = "song",
              conflicts_with_all = ["scene", "clip", "bars", "seed"])]
        to: Option<SongPosition>,
        /// 終わりのあとに、余韻のために足す秒数か、silent (余韻が鳴り終わるまで)。
        /// 足すときは、終わりですべてのトラックを止める (track-stop-now と同じ): 折り返した次の回も、--to のあとの配置も鳴らない。
        /// 曲か、余韻を足した書き出しが、音の途中で切れたら、JSON の `cut_off_db` に、終わりの 10 ミリ秒のピーク (dBFS) が出る
        /// (-60 dBFS を超えるときだけ)
        #[arg(long, value_name = "SECONDS|silent", default_value = "0")]
        tail: TailLength,
        /// (--tail silent のみ) 鳴りやまないとき (フィードバック 100 % 以上のディレイなど) に切る、終わりからの秒数。省くと 60
        #[arg(long, value_name = "SECONDS")]
        tail_limit: Option<f64>,
        /// 書き出す長さ (プロジェクトの拍子の小節数)。ループが入っていれば、そのあいだ折り返し続ける。
        /// この長さちょうどで、1 拍めから始まる: 遅れるデバイスがあっても頭に無音は入らず、終わりも欠けない。
        /// 終わりで鳴っている音や、フィルターなどの余韻のために長くするには、--tail を付ける
        #[arg(long, default_value_t = 4.0)]
        bars: f64,
        /// メトロノームを入れる (入れなければ、プロジェクトで入れてあっても書き出さない。カウントインは書き出さない)。
        /// クリックは、マスターのデバイスのあとで足す: 最後にリミッターを挿していても、そのぶんだけ天井を超えうる
        #[arg(long)]
        click: bool,
        /// フォローアクションの選び方の種。同じ種なら、いつも同じ演奏になる。省くと 0 (起動中のアプリでいま鳴っているものを
        /// 書き出すときは、アプリの種)
        #[arg(long)]
        seed: Option<u32>,
        #[arg(long, default_value_t = 48_000)]
        sample_rate: u32,
        /// PCM (i24/i16) は範囲外をクリップする。統計は変換前の値
        #[arg(long, value_enum, default_value = "f32")]
        format: Encoding,
        /// トラック・リターン・グループを、1 本ずつのファイルにもする。OUT は新しく作るフォルダになり (何かあれば断る)、`00 Master.wav` (ミックス) と、
        /// `01 <名前>.wav` からの番号つきのファイルが入る。どれも同じ長さで、頭がそろっている。取り出すのはトラックの音量・パン・ミュート・ソロの
        /// あとなので、ミュートか、ほかのソロで聞こえないトラックは、無音のファイルになる (JSON の `silenced`)。
        /// JSON の `group` のないステムを足すと、マスターに入る音になる (f32 のときだけ。足す順による丸めの差は残りうる。i24/i16 では、丸めと、0 dB を超えた
        /// ぶんの差も出る)。`mastered` が true なら、マスターの音量かデバイスか、曲の時間の線のぶん、ミックスとは違う (ステムは、マスターの前の音)。クリック (--click) が入るのは、ミックスだけ
        #[arg(long)]
        stems: bool,
        /// ミックスのピークを、この大きさ (-60〜0 dBFS) にする: 全体に、同じゲインを 1 つ掛ける (上げも下げもし、形は変えない)。
        /// 2 度鳴らして、1 度めに測る。見るのはサンプルの値で、サンプルのあいだのピーク (JSON の `true_peak_db`) は、これを超えうる。
        /// JSON の `gain_db` が、掛けたゲイン。大きさの値 (`peak_db`・`lufs`・`cut_off_db` など) は、どれも掛けたあとの値。無音なら、何も変えない。
        /// --stems なら、どのファイルにも、ミックスから決めた同じゲインを掛ける。ステムだけが 0 dB を超えることがあり、i24/i16 では切れるので、f32 を勧める
        #[arg(long, value_name = "DB", allow_negative_numbers = true)]
        normalize: Option<f64>,
        /// ミックスの聞こえる大きさを、この大きさ (-60〜0 LUFS) にする。ひずませたり抑えたりはしない: ゲインだけなので、ピークは 0 dB を超えうる
        /// (`samples_over_0db` と `true_peak_db`)。超えたくなければ、--true-peak か --normalize も付ける。そのときは、どれも超えない、
        /// いちばん大きいゲインになり、LUFS に届かなければ、JSON の `short_lu` に、足りないぶんが出る。短すぎるか無音なら、変えない
        #[arg(long, value_name = "LUFS", allow_negative_numbers = true)]
        lufs: Option<f64>,
        /// ミックスの True Peak を、この大きさ (-60〜0 dBTP) にする。見積もりなので、荒く詰まった音では、1 dB の余りを見ておく
        #[arg(long, value_name = "DBTP", allow_negative_numbers = true)]
        true_peak: Option<f64>,
        /// (--format i24 か i16 のみ) 丸めの前に、最下位ビットの大きさの雑音 (TPDF ディザー) を足す。小さい音のひずみが、一様な雑音になる。
        /// 同じ注文なら、いつも同じファイルになる。ミュートかソロで無音のステムには足さない
        #[arg(long)]
        dither: bool,
    },
    /// トラックの音を書き出して、新しいオーディオトラック (いちばん後ろ) にする。何で鳴らすかは、--song (曲) か、SCENE (スロットのクリップ)
    ///
    /// 書くのは、デバイスチェーンを出た音 (ストリップの前、32 bit 浮動小数。0 dB を超えたところも残る)。ほかのトラックを鍵にしたコンプレッサーも効いている。
    /// 新しいトラックは、音量・パン・行き先・センドと、それを動かす線と LFO を受け継ぐので、あとから直せる。もとのトラックはミュートして残し
    /// (ストリップの前からのセンドは、あとからに替える。ミュートしても鳴るため)、MIDI の割り当ても、もとに残る。Undo 1 回で全部戻る (書いたファイルは残る)。
    /// すき間のあとの配置の頭で値が飛ぶ線は、その点が多くて 7 ミリ秒手前 (無音の中) に写る。音の頭が、もとと同じ値で鳴るため。
    /// クリップは、いまのテンポのワープ: テンポを変えなければ、書いた音がそのまま鳴る。フォローアクションは、頭から鳴らし直すか止めるものだけを移す。
    /// ほかのクリップへ移るものと、書いた周の途中で動くものは、もとに残る (結果の `follow_left`)。
    ///
    /// 結果は JSON の "bounced"。断るもの: リターンとグループ、曲に何もないトラック、無音
    #[command(group(clap::ArgGroup::new("sound").args(["scene", "song"]).required(true)))]
    Bounce {
        /// トラック (番号か id:<n>)
        track: TrackRef,
        /// 鳴らすクリップのシーン (番号か id:<n>)。鍵になるトラックは、同じシーンのクリップを鳴らす
        scene: Option<SceneRef>,
        /// 曲の、そのトラックの配置を、頭から、余韻が鳴り終わるまで (60 秒まで)
        #[arg(long)]
        song: bool,
        /// クリップを何周ぶん書くか (1〜64)。無音から鳴らし、終わりの余韻は入らない
        #[arg(long, value_name = "N", conflicts_with = "song", default_value_t = 1)]
        turns: u16,
        /// --turns の最後の 1 周だけを書く。前の周の余韻が重なっているので、つなぎめなく回る (例: --turns 4 --settled)。
        /// 確率のあるノートや、時間で回る (hz の) LFO があれば、周ごとに違うので、書くのは、そのうちの 1 回
        #[arg(long, conflicts_with = "song")]
        settled: bool,
        /// もとのトラックを、同じ段で消す (Undo で戻る)。ほかのトラックの鍵になっていれば断る。残したもとは、ミュートしていても、鳴らすのとほとんど同じだけ CPU を使う:
        /// 軽くしたいなら、これを付ける
        #[arg(long)]
        replace: bool,
        /// 省くと、起動中のアプリの出力のレート (--live なしか、動いていなければ 48000)。使ったレートは、結果の `sample_rate`
        #[arg(long, value_name = "HZ")]
        sample_rate: Option<u32>,
    },
    /// オーディオクリップを切れ目で分け、ドラムのパッドと、もとと同じに鳴らすノートにする
    ///
    /// いちばん後ろにドラムのトラックを足し、同じシーンに、同じ長さのクリップを置く。スライスはノート 36 (C1) から上へ、1 枚ずつ。
    /// 切れ目は、何も付けなければ打音の頭 (音を読み込んでいるアプリが要るので、--live で)。--grid か --at なら、プロジェクトファイルでも切れる。
    /// クリップの鳴り始めは、いつも切れ目になる。
    ///
    /// もとのテンポで、もとの高さのままなら、切ったものを順に鳴らすと、もとの音にぴったり戻る。テンポを上げると、次のスライスが前の余韻を止め
    /// (どのパッドも、止めあう組 1)、下げると、あいだが空く。1 枚だけ鳴らすと、次の打音の頭が 1 ms だけ、消えながら聞こえる。
    ///
    /// もとのクリップは残り、同じシーンにある: scene-launch すると、両方が鳴って 2 重に聞こえる (結果の `doubled`)。
    /// 片方だけにするなら、もとのトラックを track-set-mute するか、もとのクリップを clip-clear する。
    /// 音量・高さ・起動の設定は写し、トラックのデバイス・音量・センド、クリップのエンベロープとフォローアクションは写さない。Undo 1 回で全部戻る。
    /// ループの折り返しで重ねる音 (`loop_fade_ms`) も写らない。
    ///
    /// 結果は JSON の "sliced" (切れ目のフレームとノート)。断るもの: ノートのクリップ、フェードのあるクリップ、64 枚を超える切り方
    ClipSlice {
        /// トラック (番号か id:<n>)
        track: TrackRef,
        /// クリップのシーン (番号か id:<n>)
        scene: SceneRef,
        /// クリップの頭から、この拍ごとに切る (1/64 以上。例: 0.5)
        #[arg(long, value_name = "BEATS", conflicts_with = "at")]
        grid: Option<f64>,
        /// 音声ファイルのこのフレームで切る (いくつでも書ける)
        #[arg(long, value_name = "FRAME")]
        at: Vec<u64>,
        /// 切れ目を答えるだけで、何も変えない
        #[arg(long)]
        dry_run: bool,
    },
    /// MIDI ファイル (.mid) の、ノートのあるトラックを並べる (何も変えない)
    ///
    /// 結果は JSON の "`midi_listing`": トラックの番号 (midi-import の --from)、名前、置けるノートと落ちるノートの数、チャンネル。
    /// テンポと拍子は見せるだけで、プロジェクトのものは変えない
    MidiRead {
        /// 読む .mid (16 MiB まで)
        path: PathBuf,
    },
    /// MIDI ファイル (.mid) のトラック 1 つを、空のスロットに、ノートのクリップとして置く (Undo 1 回で戻る)
    ///
    /// 位置と長さは、格子に寄せず、そのまま。クリップの長さは、小節に切り上げる (1024 拍まで。そこから先で始まるノートは落とす)。
    /// ノートが 4096 を超えるなら、断る。入れるのはノートだけで、テンポ・拍子・コントローラー・ピッチベンドは入らない。
    /// 結果は JSON の "`midi_placed`" (置いた数と、わけごとの落とした数)
    MidiImport {
        /// 読む .mid (16 MiB まで)
        path: PathBuf,
        /// 置く先のトラック (番号か id:<n>)
        track: TrackRef,
        /// 置く先のシーン (番号か id:<n>)
        scene: SceneRef,
        /// ファイルの中のトラックの番号 (1 始まり。midi-read の "number")
        #[arg(long, value_name = "NUMBER")]
        from: usize,
        /// このチャンネル (1 から 16) のノートだけを置く
        #[arg(long, value_name = "CHANNEL")]
        channel: Option<u8>,
    },
    /// クリップか曲のノートを、MIDI ファイル (.mid) に書く (プロジェクトは変えない)
    ///
    /// クリップは 1 周ぶんを、トラック 1 つのファイルに。--song は、テンポのトラックと、ノートのあるトラックを 1 本ずつ、
    /// 置いた配置のとおりに。四分音符は 960 tick。ミュートとソロは見ない。
    /// 書くのはノートと、テンポ・拍子・トラックの名前だけ。オーディオのクリップとエンベロープ (ピッチを動かすものも) は入らない。
    /// 結果は JSON の "`midi_written`": 書いたトラックとノートの数、書かなかったものの数
    MidiExport {
        /// 出力先の .mid (あれば、置き換える)
        out: PathBuf,
        /// 書くクリップのトラック (番号か id:<n>)
        #[arg(required_unless_present = "song", requires = "scene")]
        track: Option<TrackRef>,
        /// 書くクリップのシーン (番号か id:<n>)。曲に置いたクリップなら clip:<n>
        scene: Option<ClipRef>,
        /// 曲の全部を書く
        #[arg(long, conflicts_with_all = ["track", "scene"])]
        song: bool,
    },
    #[command(flatten)]
    File(FileAction),
    /// 編集コマンドをまとめて実行する。すべて通ったときだけ反映され、Undo 1 回でまとめて戻る
    /// (1 つでも通らなければ、何も変わらない)。COMMANDS は、コマンドの JSON の配列。
    /// 形は --live の依頼と同じで、`type` がサブコマンド名 (`-` を `_` に)、ほかは引数の名前:
    /// `aoto batch '[{"type":"track_add","name":"Bass"},{"type":"device_set_param","track":1,"device":5,"param":"gain_db","value":-6}]'`
    Batch {
        /// コマンドの JSON の配列。省略するか `-` にすると、標準入力から読む
        commands: Option<String>,
    },
    /// 手でつまみを動かす。編集は batch と同じで、envelope-arm true のあいだは、その動きを、鳴っているクリップのエンベロープに書く
    /// (書くのは放したとき。同じ --gesture の動きと合わせて、Undo 1 回で戻る)。GRIP は held (掴んでいる。released まで)、loose
    /// (しばらく動かなければ、放したことになる)、released:<時刻>。時刻は、どれも UNIX 時刻のミリ秒:
    /// `aoto --live --gesture sweep touch held '[{"type":"track_set_mix","track":1,"param":"pan","value":0.5}]' '[{"command":1,"at":1800000000000,"value":0.5}]'`
    /// ふつうの device-set-param などは、いま動かした loose と同じ
    Touch {
        grip: HandGrip,
        /// 動かすコマンドの JSON の配列。つまみを動かすコマンドだけで、同じつまみは 1 度だけ。省くと、放したことだけを伝える
        #[arg(default_value = "[]")]
        commands: String,
        /// 途中の動きの JSON の配列: コマンドの番号 (1 始まり)、動かした時刻、値。省くと、いま動いたことになる
        #[arg(default_value = "[]")]
        moves: String,
    },
    #[command(flatten)]
    Audio(AudioAction),
    #[command(flatten)]
    Command(Command),
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error(transparent)]
    Command(#[from] aoto_core::CommandError),
    /// プロジェクトファイルに対する依頼が通らなかった。
    #[error(transparent)]
    OnFile(aoto_app::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "nothing to play: a project file does not store what is playing. \
         Say what to render with --scene <SCENE> and/or --clip <TRACK> <SCENE> (e.g. `aoto render out.wav --scene 1`), \
         render the song with --song, \
         or render what the running app is playing with --live"
    )]
    NothingToPlay,
    #[error("--tail-limit goes with --tail silent: any other tail has the length you give it")]
    TailLimit,
    #[error("--clip {track} {scene}: {source}")]
    ClipSelector {
        track: String,
        scene: String,
        source: aoto_core::InvalidSelector,
    },
    #[error(
        "{name} changes what is playing, and a project file does not store playback (nothing was changed). \
         To run it on the running app, add --live. To hear a project file, use \
         `aoto render <out.wav> --scene <SCENE>` or `--clip <TRACK> <SCENE>`"
    )]
    PlaybackNeedsLive { name: String },
    #[error(
        "new / open / save / recover / recovery-discard / record-start / record-stop / song-record-start / song-record-stop / song-record-cancel / take-list / take-recover / take-discard / asset-unused / asset-purge / asset-restore / sample-outline / quit act on the running app: add --live \
         (without it, every command already reads and writes --project)"
    )]
    NeedsLive,
    #[error(
        "audio-status / audio-devices / audio-set / audio-restart act on the audio device of the running app: add --live"
    )]
    AudioNeedsLive,
    #[error(
        "the device did not open with these settings, so they were NOT changed. The running stream had to be \
         stopped for the attempt: it was reopened with the previous settings, or is being retried (see \"audio\")"
    )]
    AudioReverted(Box<aoto_ipc::AudioReport>),
    /// 演奏は終わったが、曲に並べられなかった。
    #[error(
        "the performance is over, but it was NOT laid in the song, which has not changed: {0}"
    )]
    NotLaid(String),
    #[error(
        "--expected-revision and --expected-document go with a command that changes something \
         (not with show or render, which only read, nor with the audio-* settings, which are not part of a document)"
    )]
    NothingToExpect,
    #[error(
        "--gesture goes with a command that edits the project, or with batch or touch (not with show, render, new, open or save)"
    )]
    NothingToGesture,
    #[error("touch needs its moves as a JSON array, like '[{{\"command\":1,\"at\":1800000000000,\"value\":0.5}}]': {0}")]
    Moves(serde_json::Error),
    #[error(
        "batch needs a JSON array of commands, like '[{{\"type\":\"tempo_set\",\"bpm\":120}}]' \
         (as the argument, or on standard input): {0}"
    )]
    BatchCommands(serde_json::Error),
    #[error("cannot read the batch from standard input: {0}")]
    BatchInput(std::io::Error),
    #[error("cannot reach the running aoto app at {}: {source}{}", path.display(), version_hint(source, elsewhere))]
    AppUnreachable {
        path: PathBuf,
        source: aoto_ipc::SendError,
        /// 同じフォルダで動いていた、別の版のアプリ。
        elsewhere: Vec<aoto_ipc::Elsewhere>,
    },
    /// 起動中のアプリがリクエストを通さなかった。
    #[error(transparent)]
    App(#[from] aoto_ipc::Failure),
}

/// アプリに届かなかった・応答が読めなかったときに、版の違いを疑ってもらう。
fn version_hint(source: &aoto_ipc::SendError, elsewhere: &[aoto_ipc::Elsewhere]) -> String {
    use aoto_ipc::SendError;
    match source {
        SendError::Connect(_) if !elsewhere.is_empty() => {
            let each = elsewhere
                .iter()
                .map(|own| format!("at {}, {}", own.path.display(), own.refusal));
            let each: Vec<String> = each.collect();
            format!(
                ". Another version of the app is running: {}",
                each.join("; and ")
            )
        }
        SendError::Connect(_) => format!(
            ". Is the app running? A different version of the app may be running: \
             this aoto speaks IPC protocol {} and only finds an app that speaks the same one",
            aoto_ipc::protocol_name(aoto_ipc::PROTOCOL_VERSION)
        ),
        SendError::BadResponse(_) => {
            ". A different version of the app may be running. \
             The request may already have been carried out: look at the app before sending it again"
                .to_owned()
        }
        // 読むだけの依頼か、依頼を送る前。何かを変える依頼を送ったあとなら、ここではなく「結果は分からない」になる
        // (`aoto_ipc::call`)。
        SendError::Io(_) | SendError::NoResponse => {
            ". Nothing was changed. Is the app still running? Try again".to_owned()
        }
        SendError::NoHandshake => String::new(),
    }
}

impl CliError {
    fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Self + '_ {
        |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}

/// `render` の --tail。
#[derive(Debug, Clone, Copy, PartialEq)]
enum TailLength {
    Seconds(f64),
    Silent,
}

impl std::str::FromStr for TailLength {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "silent" {
            return Ok(Self::Silent);
        }
        let seconds = text.parse().map(Self::Seconds);
        seconds.map_err(|_| "give a number of seconds, or silent")
    }
}

impl TailLength {
    /// `limit` は --tail-limit。
    fn within(self, limit: Option<f64>) -> Result<ExportTail, CliError> {
        match (self, limit) {
            (Self::Silent, limit) => Ok(ExportTail::Silent {
                limit: limit.unwrap_or(ExportTail::LIMIT_SECONDS),
            }),
            (Self::Seconds(seconds), None) => Ok(ExportTail::Seconds { seconds }),
            (Self::Seconds(_), Some(_)) => Err(CliError::TailLimit),
        }
    }
}

/// `render` の --clip の組。
fn export_clips(clip: &[String]) -> Result<Vec<ExportClip>, CliError> {
    // clap が 2 つずつ受け取っているので、端数は出ない。
    let pairs = clip.as_chunks::<2>().0.iter();
    let clips = pairs.map(|[track, scene]| {
        let invalid = |source| CliError::ClipSelector {
            track: track.clone(),
            scene: scene.clone(),
            source,
        };
        Ok(ExportClip {
            track: track.parse::<TrackRef>().map_err(invalid)?,
            scene: scene.parse::<ClipRef>().map_err(invalid)?,
        })
    });
    clips.collect()
}

fn run(cli: &Cli) -> Result<String, CliError> {
    let home = || std::env::var_os("HOME");
    let homes = Homes {
        library: LibraryHome::from_env(std::env::var_os("AOTO_LIBRARY"), home()),
        sounds: SoundHome::from_env(std::env::var_os("AOTO_SOUNDS"), home()),
    };
    run_in(cli, &aoto_ipc::socket_path(), homes)
}

/// ファイルモードで使う、プロジェクトの外にあるものの場所。
struct Homes {
    library: Result<LibraryHome, String>,
    sounds: Result<SoundHome, String>,
}

/// `socket` は、--live のときに起動中のアプリを探す場所。
fn run_in(cli: &Cli, socket: &Path, homes: Homes) -> Result<String, CliError> {
    let request = request(cli, std::io::stdin().lock())?;
    // ファイルモードでは、場所を 1 度だけ決める。読むのも、書くのも、文書の名前も、そこから。
    let file = aoto_app::ProjectFile::at(&cli.project)
        .with_library(homes.library)
        .with_sounds(homes.sounds);
    let shown = if cli.live {
        let answer = run_live(socket, &absolute_paths(request)?, &mut show_progress)?;
        if let Some(audio) = answer.audio {
            // 受け付けられたのに開けなかった設定は、成功として返さない (設定は変わっていない)。
            if audio.outcome == Some(aoto_ipc::AudioOutcome::Reverted) {
                return Err(CliError::AudioReverted(audio));
            }
            return Ok(serde_json::to_string_pretty(&audio)?);
        }
        Shown::from(answer)
    } else {
        let answer = run_file(&file, &request)?;
        let files = aoto_ipc::AssetAnswer::from(&answer);
        Shown {
            playhead: aoto_ipc::Playhead::of(&answer.project, &answer.runtime, None),
            reductions: Vec::new(),
            aftermath: answer.aftermath,
            view: ProjectView {
                revision: answer.revision,
                project: answer.project.into_project(),
                runtime: answer.runtime,
                parameters: Catalog,
                mix_parameters: aoto_core::MixCatalog,
                clip_parameters: aoto_core::ClipCatalog,
            },
            document: file.document(),
            open: None,
            sequence: None,
            recovery: Vec::new(),
            recovery_bytes: 0,
            protection: None,
            recovered: None,
            job: None,
            files,
        }
    };
    if let Some(report) = &shown.files.exported {
        return Ok(serde_json::to_string_pretty(report)?);
    }
    Ok(serde_json::to_string_pretty(&Answered::of(shown))?)
}

/// コマンドと `show` の結果。
#[derive(serde::Serialize)]
struct Answered {
    #[serde(flatten)]
    shown: Shown,
    /// 音が鳴りきる前に、頭へ戻るオーディオクリップ。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cut_clips: Vec<aoto_core::CutClip>,
    /// 鳴らすことになっているクリップのエンベロープか、曲の線が動かす値と、そのあいだ聞こえない、つまみの値。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    driven: Vec<aoto_core::DrivenValue>,
}

impl Answered {
    fn of(shown: Shown) -> Self {
        let cut_clips = aoto_core::cut_clips(&shown.view.project);
        let playhead = &shown.playhead;
        let driven = aoto_core::driven_values(
            &shown.view.project,
            playhead.sounding(&shown.view.project),
            |track| playhead.is_on_the_song(track),
            &playhead.overrides,
        );
        Self {
            shown,
            cut_clips,
            driven,
        }
    }
}

impl PresetAction {
    fn request(&self, expected: Expected) -> Result<Request, CliError> {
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

impl SoundAction {
    fn request(&self, expected: Expected) -> Result<Request, CliError> {
        Ok(match self {
            Self::Folders => Request::SoundFolders,
            // 設定ファイルに残るので、アプリに送らないときも、どこから見ても同じ場所にする。
            Self::FolderAdd { path } => Request::SoundFolderAdd {
                path: absolute(path)?,
                expected,
            },
            Self::FolderRemove { path } => Request::SoundFolderRemove {
                path: absolute(path)?,
                expected,
            },
            Self::Scan => Request::SoundScan { expected },
            Self::Search {
                words,
                min_seconds,
                max_seconds,
                sample_rate,
                channels,
                limit,
                after,
            } => Request::SoundSearch {
                query: SoundQuery {
                    words: words.join(" "),
                    min_seconds: *min_seconds,
                    max_seconds: *max_seconds,
                    sample_rate: *sample_rate,
                    channels: *channels,
                },
                limit: *limit,
                after: after.clone(),
            },
            Self::Outline { path, seen } => Request::SoundOutline {
                path: absolute(path)?,
                seen: seen.clone(),
            },
            Self::Play { path, seen, over } => Request::SoundPlay {
                path: absolute(path)?,
                seen: seen.clone(),
                over: *over,
            },
            Self::Stop => Request::SoundStop,
            Self::PlaySet { level, on_choosing } => Request::SoundPlaySet {
                change: PreviewChange {
                    level_db: *level,
                    on_choosing: *on_choosing,
                },
            },
        })
    }
}

impl TakeAction {
    fn request(&self, expected: Expected) -> Request {
        match self {
            TakeAction::RecordStart { track, scene } => Request::RecordStart {
                slot: SlotRef {
                    track: *track,
                    scene: *scene,
                },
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
            TakeAction::TakeRecover { take, track, scene } => Request::TakeRecover {
                take: take.clone(),
                slot: SlotRef {
                    track: *track,
                    scene: *scene,
                },
                expected,
            },
            TakeAction::TakeDiscard { take } => Request::TakeDiscard {
                take: take.clone(),
                expected,
            },
        }
    }
}

/// `--grid` と `--at` の言う切り方。どちらもなければ、打音の頭。
fn slice_by(grid: Option<f64>, at: &[u64]) -> SliceBy {
    match grid {
        Some(beats) => SliceBy::Grid { beats },
        None if at.is_empty() => SliceBy::Hits,
        None => SliceBy::At {
            frames: at.to_vec(),
        },
    }
}

impl FileAction {
    /// 前提の付けようがない: 読むだけか、文書によらない。
    fn reads(&self) -> bool {
        matches!(
            self,
            Self::AssetVerify
                | Self::AssetUnused
                | Self::SampleOutline { .. }
                | Self::ClipDetail { .. }
                | Self::LineDetail { .. }
                | Self::JobStatus { .. }
                | Self::JobCancel { .. }
        )
    }

    fn request(&self, expected: Expected) -> Request {
        match self {
            Self::AssetImport {
                path,
                track,
                scene,
                new_track,
                sampler,
                drums,
                pad,
                note,
                seen,
            } => Request::AssetImport {
                path: path.clone(),
                into: match (*sampler, *track, *scene) {
                    _ if drums.is_some() => pad_target(*drums, *pad, *note),
                    (Some(track), _, _) => Some(ImportTarget::Sampler { track }),
                    (None, Some(track), Some(scene)) => Some(ImportTarget::Slot { track, scene }),
                    (None, None, Some(scene)) if *new_track => {
                        Some(ImportTarget::NewAudioTrack { scene })
                    }
                    _ => None,
                },
                seen: seen.clone(),
                expected,
            },
            Self::AssetsImport {
                files,
                track,
                scene,
                drums,
                note,
            } => Request::AssetsImport {
                order: SeveralOrder {
                    files: files.clone(),
                    into: match (*track, *scene, *drums, *note) {
                        (Some(track), Some(scene), ..) => Some(Spread::Slots { track, scene }),
                        (.., Some(track), Some(note)) => Some(Spread::Pads { track, note }),
                        _ => None,
                    },
                },
                expected,
            },
            Self::SoundSlice {
                path,
                scene,
                grid,
                at,
                seen,
            } => Request::AssetImport {
                path: path.clone(),
                into: Some(ImportTarget::Sliced {
                    scene: *scene,
                    by: slice_by(*grid, at),
                }),
                seen: seen.clone(),
                expected,
            },
            Self::AssetLocate {
                asset,
                path,
                replace,
            } => Request::AssetLocate {
                asset: *asset,
                path: path.clone(),
                replace: *replace,
                expected,
            },
            Self::AssetVerify => Request::AssetVerify,
            Self::AssetUnused => Request::AssetUnused,
            Self::SampleOutline {
                asset,
                start,
                end,
                points,
            } => Request::SampleOutline {
                asset: *asset,
                part: start.zip(*end).map(|(start, end)| OutlinePart {
                    start,
                    end,
                    points: points.unwrap_or(1024),
                }),
            },
            Self::ClipDetail { track, scene } => Request::ClipDetail {
                track: *track,
                scene: *scene,
            },
            Self::LineDetail { track, target } => Request::LineDetail {
                track: *track,
                target: *target,
            },
            Self::AssetPurge => Request::AssetPurge { expected },
            Self::AssetRestore { folder } => Request::AssetRestore {
                folder: folder.clone(),
                expected,
            },
            Self::AssetCollect { folder } => Request::AssetCollect {
                folder: folder.clone(),
                expected,
            },
            Self::JobStatus { job } => Request::JobStatus { job: *job },
            Self::JobCancel { job } => Request::JobCancel { job: *job },
            Self::New => Request::New { expected },
            Self::Open { path } => Request::Open {
                path: path.clone(),
                expected,
            },
            Self::Save { path, overwrite } => Request::Save {
                path: path.clone(),
                overwrite: overwrite.clone(),
                expected,
            },
            Self::Recover { journal, force } => Request::Recover {
                journal: *journal,
                force: *force,
                expected,
            },
            Self::RecoveryDiscard { journal } => Request::RecoveryDiscard {
                journal: *journal,
                expected,
            },
            Self::Quit { discard } => Request::Quit {
                discard: *discard,
                expected,
            },
        }
    }
}

impl AudioAction {
    /// 前提の付けようがない: 読むだけか、文書によらない。
    fn reads(&self) -> bool {
        matches!(
            self,
            Self::AudioStatus
                | Self::AudioDevices
                | Self::Meters
                | Self::MeterReset
                | Self::AudioSet { .. }
                | Self::AudioRestart
                | Self::MidiStatus
                | Self::MidiSet { .. }
                | Self::MidiSend { .. }
                | Self::Take(TakeAction::TakeStatus { .. } | TakeAction::TakeList)
                | Self::Preset(PresetAction::PresetList)
                | Self::Sound(SoundAction::Folders | SoundAction::Search { .. })
        )
    }

    fn request(&self, expected: Expected) -> Result<Request, CliError> {
        Ok(match self {
            Self::AudioStatus => Request::AudioStatus,
            Self::AudioDevices => Request::AudioDevices,
            Self::Meters => Request::Meters,
            Self::MeterReset => Request::MeterReset,
            Self::AudioSet {
                device,
                sample_rate,
                buffer,
                channels,
                input,
                input_channels,
                record_offset,
            } => Request::audio_set(AudioChange {
                device: device.clone(),
                sample_rate: *sample_rate,
                buffer: *buffer,
                pair: *channels,
                input: InputChange {
                    device: input.clone(),
                    channels: *input_channels,
                    offset_frames: *record_offset,
                },
            }),
            Self::Take(action) => action.request(expected),
            Self::Preset(action) => action.request(expected)?,
            Self::Sound(action) => action.request(expected)?,
            Self::AudioRestart => Request::audio_restart(),
            Self::MidiStatus => Request::MidiStatus,
            Self::MidiSet { inputs } => Request::midi_set(midi_inputs(inputs)),
            Self::MidiSend { bytes } => Request::midi_send(bytes.clone()),
            Self::MonitorListen { listening, turn } => Request::MonitorListen {
                listening: *listening,
                turn: *turn,
                expected,
            },
            Self::ClipHear {
                track,
                scene,
                start,
                end,
                over,
            } => Request::ClipHear {
                track: *track,
                scene: *scene,
                start: *start,
                end: *end,
                over: *over,
                expected,
            },
            Self::PadPlay {
                track,
                pad,
                velocity,
            } => Request::PadPlay {
                track: *track,
                pad: *pad,
                velocity: *velocity,
                expected,
            },
            Self::MidiLearn { target, only } => Request::MidiLearn {
                target: target.0,
                only: *only,
                expected,
            },
        })
    }
}

/// `--drums` の行き先。
fn pad_target(
    track: Option<TrackRef>,
    pad: Option<PadRef>,
    note: Option<u8>,
) -> Option<ImportTarget> {
    let track = track?;
    let own = pad.map(|pad| ImportTarget::Pad { track, pad });
    own.or_else(|| Some(ImportTarget::NewPad { track, note: note? }))
}

/// 操作を、`aoto-app` に渡す依頼にする。`show` と `render` は、どちらも見せてもらうだけ。
/// `input` は、`batch` がコマンドを読む標準入力。
fn request(cli: &Cli, input: impl std::io::Read) -> Result<Request, CliError> {
    let expected = Expected {
        document: cli.expected_document,
        revision: cli.expected_revision,
    };
    let reads = match &cli.action {
        Action::Show
        | Action::Render { .. }
        | Action::MidiRead { .. }
        | Action::MidiExport { .. } => true,
        Action::File(action) => action.reads(),
        Action::Audio(action) => action.reads(),
        _ => false,
    };
    if expected != Expected::NOTHING && reads {
        return Err(CliError::NothingToExpect);
    }
    let edits = matches!(
        cli.action,
        Action::Command(_) | Action::Batch { .. } | Action::Touch { .. }
    );
    if cli.gesture.is_some() && !edits {
        return Err(CliError::NothingToGesture);
    }
    let gesture = cli.gesture.clone();
    Ok(match &cli.action {
        Action::Command(command) => Request::Dispatch {
            command: command.clone(),
            expected,
            gesture,
        },
        Action::Batch { commands } => Request::Batch {
            commands: batch_commands(commands.as_deref(), input)?,
            expected,
            gesture,
        },
        Action::Touch {
            grip,
            commands,
            moves,
        } => Request::Touch {
            gesture: gesture.unwrap_or_else(|| "touch".to_owned()),
            grip: *grip,
            commands: batch_commands(Some(commands), std::io::empty())?,
            moves: serde_json::from_str(moves).map_err(CliError::Moves)?,
            expected,
        },
        Action::Show => Request::Show,
        Action::Bounce {
            track,
            scene,
            song: _,
            turns,
            settled,
            replace,
            sample_rate,
        } => Request::Bounce {
            order: BounceOrder {
                track: *track,
                what: scene.map_or(BounceWhat::Song, |scene| BounceWhat::Clip {
                    scene,
                    turns: *turns,
                    settled: *settled,
                }),
                replace: *replace,
                sample_rate: *sample_rate,
            },
            expected,
        },
        Action::MidiRead { path } => Request::MidiRead { path: path.clone() },
        Action::MidiExport {
            out, track, scene, ..
        } => Request::MidiExport {
            order: MidiExportOrder {
                out: out.clone(),
                what: match (track, scene) {
                    (Some(track), Some(scene)) => MidiWhat::Clip {
                        track: *track,
                        scene: *scene,
                    },
                    _ => MidiWhat::Song,
                },
            },
        },
        Action::MidiImport {
            path,
            track,
            scene,
            from,
            channel,
        } => Request::MidiImport {
            order: MidiOrder {
                path: path.clone(),
                from: *from,
                channel: *channel,
                track: *track,
                scene: *scene,
            },
            expected,
        },
        Action::ClipSlice {
            track,
            scene,
            grid,
            at,
            dry_run,
        } => Request::ClipSlice {
            order: SliceOrder {
                track: *track,
                scene: *scene,
                by: slice_by(*grid, at),
                dry_run: *dry_run,
            },
            expected,
        },
        Action::Render {
            out,
            scene,
            clip,
            song,
            from,
            to,
            tail,
            tail_limit,
            bars,
            click,
            seed,
            sample_rate,
            format,
            stems,
            normalize,
            lufs,
            true_peak,
            dither,
        } => {
            let clips = export_clips(clip)?;
            let what = match (song, scene, clips.is_empty()) {
                (true, ..) => ExportWhat::Song {
                    from: *from,
                    to: *to,
                },
                // 起動中のアプリで、いま鳴っているもの。
                (_, None, true) if cli.live => ExportWhat::Playing { bars: *bars },
                (_, None, true) => return Err(CliError::NothingToPlay),
                (_, scene, _) => ExportWhat::Launched {
                    scene: *scene,
                    clips,
                    bars: *bars,
                },
            };
            Request::Export {
                order: ExportOrder {
                    out: out.clone(),
                    what,
                    tail: tail.within(*tail_limit)?,
                    click: *click,
                    seed: *seed,
                    sample_rate: *sample_rate,
                    format: match format {
                        Encoding::F32 => ExportFormat::F32,
                        Encoding::I24 => ExportFormat::I24,
                        Encoding::I16 => ExportFormat::I16,
                    },
                    stems: *stems,
                    normalize: *normalize,
                    lufs: *lufs,
                    true_peak: *true_peak,
                    dither: *dither,
                },
            }
        }
        Action::File(action) => action.request(expected),
        Action::Audio(action) => action.request(expected)?,
    })
}

/// 秒。`nan` と `inf` は、起動中のアプリへ送ると「条件なし」になってしまう (JSON に書けない) ので、ここで断る。
fn seconds(text: &str) -> Result<f64, String> {
    let seconds = text
        .parse()
        .ok()
        .filter(|seconds: &f64| seconds.is_finite());
    seconds.ok_or_else(|| "expected a number of seconds, like 0.5".to_owned())
}

/// `midi-send` の 1 バイト。
fn hex_byte(text: &str) -> Result<u8, String> {
    let digits = text.len() == 2 && text.bytes().all(|digit| digit.is_ascii_hexdigit());
    match u8::from_str_radix(text, 16) {
        Ok(byte) if digits => Ok(byte),
        _ => Err("expected a byte as two hex digits, like 90 or 3C".to_owned()),
    }
}

/// `midi-set` の言葉。`all` と `none` は、1 つだけ書いたときの言葉 (並べて書けば、そういう `id` の入力を探して断られる)。
fn midi_inputs(words: &[String]) -> MidiInputs {
    match words {
        [word] if word == "all" => MidiInputs::All,
        [word] if word == "none" => MidiInputs::Only(Vec::new()),
        ids => MidiInputs::Only(ids.to_vec()),
    }
}

/// `batch` のコマンドの並び。引数がないか `-` なら、`input` (標準入力) から読む。
fn batch_commands(
    argument: Option<&str>,
    mut input: impl std::io::Read,
) -> Result<Vec<Command>, CliError> {
    let mut read = String::new();
    let text = match argument {
        Some(text) if text != "-" => text,
        _ => {
            input
                .read_to_string(&mut read)
                .map_err(CliError::BatchInput)?;
            &read
        }
    };
    serde_json::from_str(text).map_err(CliError::BatchCommands)
}

/// プロジェクトファイルに対して実行する。
fn run_file(file: &aoto_app::ProjectFile, request: &Request) -> Result<aoto_ipc::View, CliError> {
    file.answer(request)
        .map_err(|error| match (error, request) {
            (aoto_app::Error::PlaybackNeedsApp, Request::Touch { .. }) => {
                CliError::PlaybackNeedsLive {
                    name: "touch".to_owned(),
                }
            }
            (aoto_app::Error::PlaybackNeedsApp, Request::Dispatch { command, .. }) => {
                CliError::PlaybackNeedsLive {
                    name: subcommand_name(command),
                }
            }
            (aoto_app::Error::DocumentNeedsApp, _) => CliError::NeedsLive,
            (aoto_app::Error::Audio(_), _) => CliError::AudioNeedsLive,
            (error, _) => CliError::OnFile(error),
        })
}

/// コマンドのサブコマンド名 (`clip-launch` など)。
fn subcommand_name(command: &Command) -> String {
    serde_json::to_value(command)
        .ok()
        .and_then(|json| Some(json.get("type")?.as_str()?.replace('_', "-")))
        .unwrap_or_default()
}

/// アプリは別の場所で動いているので、相対パスはここ (CLI を実行した場所) を基準に直して渡す。
fn absolute(path: &Path) -> Result<PathBuf, CliError> {
    std::path::absolute(path).map_err(CliError::io(path))
}

/// 起動中のアプリに送る形にする。
fn absolute_paths(request: Request) -> Result<Request, CliError> {
    Ok(match request {
        Request::Open { path, expected } => Request::Open {
            path: absolute(&path)?,
            expected,
        },
        Request::Save {
            path,
            overwrite,
            expected,
        } => Request::Save {
            path: path.as_deref().map(absolute).transpose()?,
            overwrite,
            expected,
        },
        Request::AssetImport {
            path,
            into,
            seen,
            expected,
        } => Request::AssetImport {
            path: absolute(&path)?,
            into,
            seen,
            expected,
        },
        Request::Export { order } => Request::Export {
            order: ExportOrder {
                out: absolute(&order.out)?,
                ..order
            },
        },
        Request::AssetCollect { folder, expected } => Request::AssetCollect {
            folder: absolute(&folder)?,
            expected,
        },
        Request::AssetLocate {
            asset,
            path,
            replace,
            expected,
        } => Request::AssetLocate {
            asset,
            path: absolute(&path)?,
            replace,
            expected,
        },
        Request::SoundPlay { path, seen, over } => Request::SoundPlay {
            path: absolute(&path)?,
            seen,
            over,
        },
        Request::MidiRead { path } => Request::MidiRead {
            path: absolute(&path)?,
        },
        Request::MidiExport { order } => Request::MidiExport {
            order: MidiExportOrder {
                out: absolute(&order.out)?,
                ..order
            },
        },
        Request::AssetsImport { order, expected } => {
            let files = order.files.iter().map(|path| absolute(path));
            Request::AssetsImport {
                order: SeveralOrder {
                    files: files.collect::<Result<_, _>>()?,
                    ..order
                },
                expected,
            }
        }
        Request::MidiImport { order, expected } => Request::MidiImport {
            order: MidiOrder {
                path: absolute(&order.path)?,
                ..order
            },
            expected,
        },
        Request::Show
        | Request::JobStatus { .. }
        | Request::JobCancel { .. }
        | Request::AssetVerify
        | Request::Bounce { .. }
        | Request::ClipSlice { .. }
        | Request::AssetUnused
        | Request::SampleOutline { .. }
        | Request::ClipDetail { .. }
        | Request::LineDetail { .. }
        | Request::AssetPurge { .. }
        | Request::AssetRestore { .. }
        | Request::Dispatch { .. }
        | Request::Batch { .. }
        | Request::Touch { .. }
        | Request::New { .. }
        | Request::Quit { .. }
        | Request::Recover { .. }
        | Request::RecoveryDiscard { .. }
        | Request::AudioStatus
        | Request::AudioDevices
        | Request::Meters
        | Request::AudioSet { .. }
        | Request::AudioRestart { .. }
        | Request::MidiStatus
        | Request::MidiSet { .. }
        | Request::MidiSend { .. }
        | Request::MidiLearn { .. }
        | Request::PadPlay { .. }
        | Request::ClipHear { .. }
        | Request::MonitorListen { .. }
        | Request::RecordStart { .. }
        | Request::RecordStop { .. }
        | Request::SongRecordStart { .. }
        | Request::SongRecordStop { .. }
        | Request::SongRecordCancel { .. }
        | Request::TakeStatus { .. }
        | Request::TakeList
        | Request::TakeRecover { .. }
        | Request::TakeDiscard { .. }
        | Request::PresetSave { .. }
        | Request::PresetList
        | Request::PresetLoad { .. }
        | Request::PresetRename { .. }
        | Request::PresetDelete { .. }
        | Request::LibrarySet { .. }
        | Request::SoundFolders
        | Request::SoundFolderAdd { .. }
        | Request::SoundFolderRemove { .. }
        | Request::SoundScan { .. }
        | Request::SoundSearch { .. }
        | Request::SoundOutline { .. }
        | Request::SoundStop
        | Request::MeterReset
        | Request::SoundPlaySet { .. } => request,
    })
}

/// 起動中のアプリに対して実行する。画面と音にそのまま反映される。
/// 実行されうるのは、最初に送った 1 通だけ。応答が届く前に接続が切れたら、同じ `id` で 1 度だけ尋ね直し、
/// それでも分からなければ「結果は分からない」で終わる (`aoto_ipc::call`)。
///
/// 依頼が仕事を始めたら (音声ファイルの取り込みなど)、終わるまで尋ね続け、その結果を、依頼への答えとして返す。
/// 仕事の名前と、そのあいだの進み具合を `progress` に渡す。途中で止められても (Ctrl-C)、仕事は進む。
fn run_live(
    socket: &Path,
    request: &Request,
    progress: &mut dyn FnMut(Progress),
) -> Result<Answer, CliError> {
    let ask = |request: &Request| match aoto_ipc::call(socket, request) {
        Ok(Response::Ok(answer)) => Ok(*answer),
        Ok(Response::Error(failure)) => Err(CliError::App(failure)),
        Err(source) => Err(CliError::AppUnreachable {
            elsewhere: match source {
                aoto_ipc::SendError::Connect(_) => aoto_ipc::elsewhere(socket),
                _ => Vec::new(),
            },
            path: socket.to_owned(),
            source,
        }),
    };
    let answer = ask(request)?;
    // 録音は、頼んだだけでは始まりも終わりもしない。結果が出るまで待つ。
    match request {
        Request::RecordStart { .. } => return follow_take(&ask, answer, progress, Until::Begun),
        Request::RecordStop { .. } => return follow_take(&ask, answer, progress, Until::Settled),
        Request::SongRecordStop { .. } => return laid(answer),
        _ => {}
    }
    let Some(job) = answer.started else {
        return Ok(answer);
    };
    progress(Progress::Begun(job));
    let mut pause = FIRST_POLL;
    loop {
        std::thread::sleep(pause);
        pause = pause.saturating_mul(2).min(POLL);
        let answer = match ask(&Request::JobStatus { job }) {
            // 混んでいるだけ。仕事のことは、また尋ねる。
            Err(CliError::App(Failure::Busy | Failure::Timeout)) => continue,
            Err(CliError::App(Failure::NoSuchJob { .. }) | CliError::AppUnreachable { .. }) => {
                progress(Progress::Over);
                return Err(CliError::App(Failure::OutcomeUnknown {
                    message: format!(
                        "the app stopped answering about job {job}, which this command started \
                         (the app may have quit). Whether it finished is unknown"
                    ),
                }));
            }
            answer => answer,
        };
        match answer {
            Ok(answer) => {
                let Some(line) = still_going(&answer, job) else {
                    progress(Progress::Over);
                    // 書き出すものは、仕事にならない依頼と同じ形。
                    return Ok(answer.of_finished_job());
                };
                progress(Progress::Going(&line));
            }
            Err(error) => {
                progress(Progress::Over);
                return Err(error);
            }
        }
    }
}

/// 仕事 `job` がまだ進んでいれば、その進み具合の行。音のフォルダを調べる仕事と、見つけた音を読む仕事は、ほかの仕事と並んで進む。
fn still_going(answer: &Answer, job: JobId) -> Option<String> {
    let AssetAnswer {
        scan, read, export, ..
    } = &*answer.files;
    let beside = [scan, read, export].into_iter().flatten();
    (answer.job.as_deref().into_iter())
        .chain(beside)
        .find(|now| now.id == job && now.state != JobState::Done)
        .map(progress_line)
}

/// 録音の、どこまで待つか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Until {
    /// 入力が届き始めるまで (`record-start`)。届かずに終わったら、失敗。
    Begun,
    /// 行き先が決まるまで (`record-stop`)。
    Settled,
}

/// 録音 `answer.recording` が、`until` まで進むのを待つ。入力を使えずに終わったら、その断りにする。
/// 途中で止められても (Ctrl-C)、録音は進む。
///
/// 演奏を曲に並べた答え。並べられなかったら、失敗にする。
fn laid(answer: Answer) -> Result<Answer, CliError> {
    let result = answer.files.song_recorded.as_ref();
    match result.and_then(|result| result.problem.clone()) {
        Some(problem) => Err(CliError::NotLaid(problem)),
        None => Ok(answer),
    }
}

/// 結果は、いつもテイクの名前で尋ねる。ほかの人が次の録音を始めていても、別の録音の結果を返さない。アプリがその名前を忘れていたら、
/// 結果は分からない。
fn follow_take(
    ask: &dyn Fn(&Request) -> Result<Answer, CliError>,
    mut answer: Answer,
    progress: &mut dyn FnMut(Progress),
    until: Until,
) -> Result<Answer, CliError> {
    let Some(take) = (answer.files.recording.as_ref()).map(|recording| recording.take.clone())
    else {
        return Ok(answer);
    };
    loop {
        if let Some(result) = answer.files.take.as_ref().filter(|it| it.take == take) {
            progress(Progress::Over);
            return match (&result.fate, &result.refusal) {
                (_, Some(refusal)) if result.frames == 0 => Err(CliError::App(Failure::Audio {
                    reason: refusal.reason,
                    message: refusal.message.clone(),
                })),
                (TakeFate::Nothing, _) if until == Until::Begun => {
                    Err(CliError::App(Failure::Cancelled {
                        message: format!("recording {take} was stopped before it began"),
                    }))
                }
                _ => Ok(answer),
            };
        }
        let now = answer.files.recording.as_ref();
        if let Some(now) = now.filter(|now| now.take == take) {
            let begun = matches!(now.state, RecordState::Waiting | RecordState::Recording);
            if begun && until == Until::Begun {
                progress(Progress::Over);
                return Ok(answer);
            }
            progress(Progress::Going(match now.state {
                RecordState::Opening => {
                    "record: opening the input (macOS may be asking for permission)"
                }
                RecordState::Waiting => "record: waiting to start",
                RecordState::Recording => "record: recording until the next boundary",
                RecordState::Finishing => "record: writing the rest",
                RecordState::Publishing => "record: putting it into the project",
            }));
        }
        std::thread::sleep(POLL);
        let status = Request::TakeStatus { take: take.clone() };
        answer = loop {
            let why = match ask(&status) {
                Err(CliError::App(Failure::Busy | Failure::Timeout)) => {
                    std::thread::sleep(POLL);
                    continue;
                }
                Err(CliError::AppUnreachable { .. }) => {
                    "the app stopped answering (it may have quit)"
                }
                Err(CliError::App(Failure::NoSuchTake { .. })) => {
                    "the app does not know it any more"
                }
                answer => break answer?,
            };
            progress(Progress::Over);
            return Err(CliError::App(Failure::OutcomeUnknown {
                message: format!(
                    "how recording {take} ended is unknown: {why}. If anything was recorded and not \
                     thrown away, it is kept: `aoto --live take-list`"
                ),
            }));
        };
    }
}

/// 仕事の結果を尋ねる間隔。すぐに終わるものを待たせないよう、短いところから延ばす。
const FIRST_POLL: Duration = Duration::from_millis(10);
const POLL: Duration = Duration::from_millis(200);

/// 待っているあいだに、端末に出すこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress<'a> {
    /// 仕事が始まった。
    Begun(JobId),
    /// 進み具合の行。前の行を書き換える。
    Going(&'a str),
    /// 終わった。進み具合の行を消す。
    Over,
}

impl Progress<'_> {
    /// 端末に書くもの。始まった仕事の行だけは残る: 途中で止めた人が、その行で、あとから結果を読める (#120)。
    fn text(self) -> String {
        match self {
            Self::Begun(job) => format!(
                "job {job} goes on in the app even if this command is stopped. \
                 To read its result later: aoto --live job-status {job}\n"
            ),
            Self::Going(line) => format!("\r\x1b[K{line}"),
            Self::Over => "\r\x1b[K".to_owned(),
        }
    }
}

/// 進み具合を、標準エラーに書く (端末のときだけ: ファイルやパイプに書くのは、これまでどおりエラーの JSON だけ)。
fn show_progress(progress: Progress) {
    use std::io::IsTerminal as _;
    let mut to = std::io::stderr();
    if to.is_terminal() {
        // 書けなくても、仕事には関わらない。
        let _ = write!(to, "{}", progress.text()).and_then(|()| to.flush());
    }
}

/// 進み具合の 1 行 (`import 42% (450 / 1024 MiB)`)。
fn progress_line(job: &Job) -> String {
    const MIB: u64 = 1024 * 1024;
    let name = job.kind.name();
    let done = job.done_bytes / MIB;
    match (job.state, job.total_bytes) {
        (JobState::Cancelling, _) => format!("{name}: cancelling"),
        (_, None) => match job.found {
            Some(found) => format!("{name}: {found} sounds"),
            None => name.to_owned(),
        },
        (_, Some(total)) => {
            let percent = job.done_bytes.saturating_mul(100) / total.max(1);
            format!("{name} {percent}% ({done} / {} MiB)", total / MIB)
        }
    }
}

/// 1 行書いて、書けたら `code` で終わる。書き込めなければ (パイプの先が閉じたなど) 失敗で終わる。
fn emit(mut to: impl Write, line: &str, code: ExitCode) -> ExitCode {
    match writeln!(to, "{line}") {
        Ok(()) => code,
        Err(_) => ExitCode::FAILURE,
    }
}

/// デバイスのパラメータの表を、ヘルプに載せる文にする。範囲・単位・既定値は `aoto_core` の表
/// ([`aoto_core::ParamId::descriptor`]) から作る (ここに数を書かない)。
fn parameters_help() -> String {
    let rows = Catalog::descriptors().map(|parameter| {
        format!(
            "  {:<16} {:<15} {}. default {}",
            parameter.id.name(),
            home_of(&parameter),
            parameter.allowed(),
            parameter.default,
        )
    });
    let header = format!(
        "PARAM (name, what has it, VALUE. pad: a pad of the instrument drums, written pad:<PAD> as the device):\n  {:<16} {:<15} VALUE",
        "PARAM", "DEVICE"
    );
    std::iter::once(header)
        .chain(rows)
        .collect::<Vec<_>>()
        .join("\n")
}

/// パラメータを持つもの: デバイスの種類と、ドラムのパッド。
fn home_of(parameter: &aoto_core::ParamDescriptor) -> String {
    let device = parameter.device.name();
    match parameter.pads {
        aoto_core::PadUse::Never => device.to_owned(),
        aoto_core::PadUse::Both => format!("{device}, pad"),
        aoto_core::PadUse::Only => "pad".to_owned(),
    }
}

/// ストリップとマスターの値の表を、ヘルプに載せる文にする ([`aoto_core::MixParam::descriptor`] から作る)。
fn mix_parameters_help() -> String {
    let rows = MixParam::ALL.map(|param| {
        let row = param.descriptor();
        format!(
            "  {:<14} {}. default {}",
            param.name(),
            row.allowed(),
            row.default
        )
    });
    format!("PARAM:\n{}", rows.join("\n"))
}

/// オーディオクリップの値の表を、ヘルプに載せる文にする ([`aoto_core::ClipParam::descriptor`] から作る)。
fn clip_parameters_help() -> String {
    let rows = ClipParam::ALL.map(|param| {
        let row = param.descriptor();
        format!(
            "  {:<14} {}. default {}",
            param.name(),
            row.allowed(),
            row.default
        )
    });
    format!("PARAM:\n{}", rows.join("\n"))
}

/// `aoto` のコマンドの定義。値を設定するコマンドのヘルプに、値の表を足したもの。
fn command() -> clap::Command {
    <Cli as clap::CommandFactory>::command()
        .mut_subcommand("device-set-param", |sub| sub.after_help(parameters_help()))
        .mut_subcommand("track-set-mix", |sub| sub.after_help(mix_parameters_help()))
        .mut_subcommand("clip-set-sound", |sub| {
            sub.after_help(clip_parameters_help())
        })
}

/// 終了コード。`aoto --help` の「終了コード」と同じ。
const EXIT_FAILED: u8 = 1;
/// 結果が分からない (`outcome_unknown`)。
const EXIT_OUTCOME_UNKNOWN: u8 = 3;
/// もう実行してある (`already_done`)。
const EXIT_ALREADY_DONE: u8 = 4;
/// 競合 (`conflict`)。
const EXIT_CONFLICT: u8 = 5;
/// 待ちきれなかった (`locked`)。
const EXIT_LOCKED: u8 = 6;
/// 実行されたが、ディスクへの書き出しを確かめられなかった (`not_durable`)。ほかの失敗と違って、状態は変わっている。
const EXIT_NOT_DURABLE: u8 = 7;
/// 仕事をやめた (`cancelled`)。
const EXIT_CANCELLED: u8 = 8;
/// 別の仕事が進んでいるので、始めなかった (`job_running`)。
const EXIT_JOB_RUNNING: u8 = 9;

/// 失敗を、標準エラーに書く 1 行 (JSON) と終了コードにする。
///
/// どの失敗にも `error` (文)。起動中のアプリが返した断りには `kind` (種類) も付く。「もう実行してある」には、
/// 分かっていること (`succeeded`、通らなかったならその種類 `failure`、通ったなら `document` / `revision` / `sequence`) が並ぶ。
fn failure_report(error: &CliError) -> (String, u8) {
    let mut report = serde_json::Map::new();
    report.insert("error".to_owned(), error.to_string().into());
    let mut code = EXIT_FAILED;
    if let CliError::AudioReverted(audio) = error {
        report.insert("kind".to_owned(), "audio_reverted".into());
        report.insert(
            "audio".to_owned(),
            serde_json::to_value(audio).unwrap_or_default(),
        );
    }
    if let CliError::NotLaid(_) = error {
        report.insert("kind".to_owned(), "not_laid".into());
    }
    if let CliError::App(failure) = error {
        // 断りの JSON は `{"kind": …, ほかの項目}`。文 (`message`) は `error` に入っているので、写さない。
        let known = serde_json::to_value(failure).unwrap_or_default();
        for (key, value) in known.as_object().into_iter().flatten() {
            if key != "message" {
                report.insert(key.clone(), value.clone());
            }
        }
        code = match failure {
            aoto_ipc::Failure::OutcomeUnknown { .. } => EXIT_OUTCOME_UNKNOWN,
            aoto_ipc::Failure::AlreadyDone { .. } => EXIT_ALREADY_DONE,
            aoto_ipc::Failure::LineTooLong { .. }
            | aoto_ipc::Failure::BadRequest { .. }
            | aoto_ipc::Failure::Timeout
            | aoto_ipc::Failure::Busy
            | aoto_ipc::Failure::Rejected { .. }
            | aoto_ipc::Failure::Stale { .. }
            | aoto_ipc::Failure::Unsaved { .. }
            | aoto_ipc::Failure::Quitting { .. }
            | aoto_ipc::Failure::NoSuchJob { .. }
            | aoto_ipc::Failure::Replaced { .. }
            | aoto_ipc::Failure::NotAnswering { .. }
            | aoto_ipc::Failure::SoundGone { .. }
            | aoto_ipc::Failure::NothingToSlice { .. }
            | aoto_ipc::Failure::TooManySlices { .. }
            | aoto_ipc::Failure::SoundChanged { .. }
            | aoto_ipc::Failure::SoundNotDownloaded { .. }
            | aoto_ipc::Failure::NotArmed { .. }
            | aoto_ipc::Failure::AlreadyRecording { .. }
            | aoto_ipc::Failure::NotRecording { .. }
            | aoto_ipc::Failure::TakeInUse { .. }
            | aoto_ipc::Failure::NoSuchTake { .. }
            | aoto_ipc::Failure::Audio { .. }
            | aoto_ipc::Failure::ProtocolMismatch { .. } => EXIT_FAILED,
            aoto_ipc::Failure::Conflict { .. } => EXIT_CONFLICT,
            aoto_ipc::Failure::Locked { .. } => EXIT_LOCKED,
            aoto_ipc::Failure::NotDurable { .. } => EXIT_NOT_DURABLE,
            aoto_ipc::Failure::Cancelled { .. } => EXIT_CANCELLED,
            aoto_ipc::Failure::JobRunning { .. } => EXIT_JOB_RUNNING,
        };
    }
    // プロジェクトファイルに対する依頼の断りも、起動中のアプリの断りと同じ種類・同じ終了コードにする。
    if let CliError::OnFile(refused) = error {
        let kind = if refused.is_conflict() {
            Some(("conflict", EXIT_CONFLICT))
        } else if refused.is_locked() {
            Some(("locked", EXIT_LOCKED))
        } else if refused.is_not_durable() {
            Some(("not_durable", EXIT_NOT_DURABLE))
        } else {
            None
        };
        if let Some((kind, exit)) = kind {
            report.insert("kind".to_owned(), kind.into());
            code = exit;
        }
    }
    (serde_json::Value::Object(report).to_string(), code)
}

/// `--seen` を書き忘れたら、どこで見るかを添える。
fn explained(mut error: clap::Error) -> clap::Error {
    let unseen = matches!(
        error.get(ContextKind::InvalidArg),
        Some(ContextValue::Strings(args)) if args.iter().any(|arg| arg.starts_with("--seen"))
    );
    if error.kind() == ErrorKind::MissingRequiredArgument && unseen {
        let tip = "先に aoto preset-list で見て、そのプリセットの \"seen\" を --seen に書く \
                   (そのあとで別のものに替わっていれば、断る)";
        error.insert(
            ContextKind::Suggested,
            ContextValue::StyledStrs(vec![tip.into()]),
        );
    }
    error
}

fn main() -> ExitCode {
    let matches = command()
        .try_get_matches()
        .unwrap_or_else(|error| explained(error).exit());
    let cli = match <Cli as clap::FromArgMatches>::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(error) => error.exit(),
    };
    match run(&cli) {
        Ok(json) => emit(std::io::stdout(), &json, ExitCode::SUCCESS),
        Err(error) => {
            let (line, code) = failure_report(&error);
            emit(std::io::stderr(), &line, ExitCode::from(code))
        }
    }
}

#[cfg(test)]
mod tests {
    use aoto_audiofile::{Format, WavWriter};

    use super::*;

    /// ライブラリは持たせない: テストが、利用者の本物のフォルダに触ることはない。
    pub(super) fn run_with(cli: &Cli, socket: &Path) -> Result<String, CliError> {
        let nowhere = || "this is a test".to_owned();
        let homes = Homes {
            library: Err(nowhere()),
            sounds: Err(nowhere()),
        };
        run_in(cli, socket, homes)
    }

    use aoto_core::ParamId;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Action {
        Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
            .expect("parse")
            .action
    }

    /// 読むだけの行に前提を書いたら、黙って捨てずに断る。変える行では、依頼に入る。
    #[test]
    fn a_premise_on_a_line_that_only_reads_is_refused() {
        for (line, reads) in [
            ("midi-read a.mid", true),
            ("render a.wav --song", true),
            ("midi-export a.mid --song", true),
            ("show", true),
            ("midi-import a.mid 1 1 --from 1", false),
        ] {
            let words = ["aoto", "--expected-revision", "5"].into_iter();
            let cli = Cli::try_parse_from(words.chain(line.split(' '))).expect("a line");
            let refused = matches!(
                request(&cli, std::io::empty()),
                Err(CliError::NothingToExpect)
            );
            assert_eq!(refused, reads, "{line}");
        }
    }

    /// 受け付けられたのに開けなかった設定は、成功として返さない: 終了コードは 1 で、種類と、いまの音声の状態が付く。
    #[test]
    fn a_reverted_audio_setting_is_reported_as_a_failure_with_its_kind_and_the_status() {
        let report: aoto_ipc::AudioReport = serde_json::from_value(serde_json::json!({
            "outcome": "reverted",
            "status": {
                "serial": 2, "state": "running",
                "settings": { "device": "default", "sample_rate": "default", "buffer": "default" },
                "stream": null, "xruns": 0, "retry": null,
                "events": [{ "serial": 2, "kind": "reverted" }], "warnings": [],
                "monitoring": { "state": "off", "latency_ms": null, "underruns": 0, "overruns": 0, "turn": 0 },
                "preview": { "settings": { "level_db": -12, "on_choosing": false }, "sound": null }
            }
        }))
        .expect("a report");
        let (line, code) = failure_report(&CliError::AudioReverted(Box::new(report)));
        assert_eq!(code, EXIT_FAILED);
        let line: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(line["kind"], "audio_reverted");
        assert_eq!(line["audio"]["outcome"], "reverted");
        assert_eq!(line["audio"]["status"]["events"][0]["kind"], "reverted");
        assert!(line["error"]
            .as_str()
            .expect("text")
            .contains("NOT changed"));
    }

    /// CLI の定義とヘルプを、テストのスレッド (2 MB) の半分のスタックで組み立てられる。最適化しないビルドの clap は、
    /// enum 1 つのサブコマンドを 1 つの関数で組み立てるので、variant が増えると、そのうち、どのテストでもスタックがあふれる。
    #[test]
    fn the_whole_cli_is_built_and_read_in_a_small_stack() {
        const KIB: usize = 1024;
        eprintln!(
            "このテストが stack overflow で落ちたら、1 つの enum のサブコマンドが多すぎます。\
             いちばん大きい組を、意味の切れ目で 2 つに分けてください (スタックは増やさない)。組があるのは 2 か所: \
             crates/aoto-cli/src/main.rs の Action・FileAction・AudioAction などと、\
             crates/aoto-core/src/command.rs の commands!。"
        );
        let small = std::thread::Builder::new().stack_size(KIB << 10);
        let built = small.spawn(|| {
            let help = command().render_long_help().to_string();
            let read = Cli::try_parse_from(["aoto", "tempo-set", "99"]).expect("parse");
            (help, read.action)
        });
        let (help, action) = built.expect("a thread").join().expect("built");
        assert!(help.contains("clip-duplicate"));
        assert_eq!(action, Action::Command(Command::TempoSet { bpm: 99.0 }));
    }

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
        command().debug_assert();
    }

    /// 音量の包絡と大きさは、FM でも使うので `amp_*` とも書ける。同じ依頼になり、ヘルプにもその名前がある。
    #[test]
    fn the_amp_names_mean_the_values_of_the_sampler() {
        let read = |name: &str| {
            let action = parse(&["device-set-param", "1", "1", name, "0.5"]);
            format!("{action:?}")
        };
        let mut sub = command();
        let sub = sub.find_subcommand_mut("device-set-param");
        let help = sub
            .expect("device-set-param")
            .render_long_help()
            .to_string();
        for own in ["attack_ms", "decay_ms", "sustain", "release_ms", "gain_db"] {
            let (amp, stored) = (format!("amp_{own}"), format!("smp_{own}"));
            assert_eq!(read(&amp), read(&stored));
            assert!(help.contains(&amp), "{amp} is not in the help");
        }
    }

    /// 説明のはじめのかっこに並ぶ名前は、選べる値の名前と、同じ順。書き方の説明が添えてあってもよい。
    #[test]
    fn the_doc_of_a_choice_names_the_values_it_takes() {
        let mut named = 0;
        for param in ParamId::all() {
            let aoto_core::Range::Choice { choices } = param.descriptor().range else {
                continue;
            };
            // 値が多いので、並べずに、書き方や使い方を説明している。
            if matches!(
                param,
                ParamId::DelaySync | ParamId::ArpRate | ParamId::ScaleType
            ) {
                continue;
            }
            let value = clap::ValueEnum::to_possible_value(&param).expect("a value");
            let doc = value.get_help().expect("a doc").to_string();
            let Some((_, listed)) = doc.split_once(" (") else {
                continue;
            };
            let listed = listed.split(')').next().expect("a list");
            // かっこの中の説明に、ほかのパラメータの名前が出ることがある (arp_style の arp_seed)。
            let mut told: Vec<&str> = Vec::new();
            for own in listed
                .split(|own: char| !own.is_ascii_alphanumeric() && !"_#".contains(own))
                .filter(|own| !own.is_empty() && !ParamId::all().any(|other| other.name() == *own))
            {
                if !told.contains(&own) {
                    told.push(own);
                }
            }
            let taken: Vec<&str> = choices.iter().filter_map(|own| own.choice_name()).collect();
            assert_eq!(told, taken, "{param}: {doc}");
            named += 1;
        }
        assert!(named > 20, "{named} docs name their values");
    }

    /// パラメータの範囲・単位・既定値は、`aoto_core` の表 1 つから来る。ヘルプ・コマンドの検査・`show` の一覧が
    /// 食い違わないことを、表の行ごとに確かめる (ヘルプの文は、ここに書いた形と突き合わせる)。
    #[test]
    fn the_help_validation_and_show_agree_on_every_parameter() {
        let mut sub = command();
        let help = sub
            .find_subcommand_mut("device-set-param")
            .expect("device-set-param")
            .render_long_help()
            .to_string();
        let mut session = aoto_core::Session::default();
        let add = Command::TrackAdd {
            name: "T".to_owned(),
        };
        session.dispatch(&add).expect("track");
        let shown = serde_json::to_value(session.view()).expect("view");
        let shown = shown["parameters"].as_array().expect("parameters").clone();
        assert_eq!(shown.len(), ParamId::all().count());
        // 新しいトラックのチェーンにない種類のデバイスは、その種類の入る部分に挿す。
        for kind in aoto_core::DeviceKind::ALL {
            let track = &session.project().tracks[0];
            if !track.devices.iter().any(|device| device.kind() == kind) {
                let insert = Command::DeviceInsert {
                    track: 1.into(),
                    position: match kind.part() {
                        aoto_core::ChainPart::Notes => 1,
                        _ => 3,
                    },
                    kind,
                    chain: None,
                };
                session.dispatch(&insert).expect("insert");
            }
        }
        let pad = Command::PadAdd {
            track: 1.into(),
            note: 36,
            asset: None,
            low: None,
            high: None,
            name: None,
        };
        session.dispatch(&pad).expect("a pad");
        let devices = session.project().tracks[0].devices.clone();
        for (param, shown) in ParamId::all().zip(&shown) {
            let parameter = param.descriptor();
            assert_eq!(
                shown,
                &serde_json::to_value(parameter).expect("json"),
                "{param}"
            );
            assert_eq!(shown["id"], param.name());
            // ヘルプの行: 名前、デバイス、取れる値、既定値。
            let row = match parameter.range {
                aoto_core::Range::Number {
                    min,
                    max,
                    off,
                    integer,
                } => format!(
                    "{}{}between {min} and {max}{}. default {}",
                    off.map_or_else(String::new, |off| format!("{off} (off) or ")),
                    if integer { "a whole number " } else { "" },
                    parameter.unit.suffix(),
                    parameter.default,
                ),
                aoto_core::Range::Choice { choices } => format!(
                    "one of {}. default {}",
                    choices
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", "),
                    shown["default"].as_str().expect("choice"),
                ),
            };
            let line = help
                .lines()
                .find(|line| line.split_whitespace().next() == Some(param.name()))
                .unwrap_or_else(|| panic!("{param} がヘルプにありません:\n{help}"));
            assert!(
                line.ends_with(&row),
                "{param}: ヘルプ「{line}」と表「{row}」が合いません"
            );
            // ヘルプにある持ち主のすべてに、書ける。ないものには、書けない。
            let owners = line.trim_end_matches(&row);
            let on_a_device = parameter.pads != aoto_core::PadUse::Only;
            let on_a_pad = parameter.pads != aoto_core::PadUse::Never;
            assert_eq!(owners.contains(parameter.device.name()), on_a_device);
            assert_eq!(owners.trim_end().ends_with("pad"), on_a_pad, "{line}");
            // コマンドの検査: 表の端と既定値は通り、端の外は通らない。
            let mut set = |value: aoto_core::ParamValue| {
                let kinds = devices.iter().map(aoto_core::Device::kind);
                let place = kinds.zip(1..).find(|(kind, _)| *kind == param.device());
                let device = place.expect("a device of every kind").1;
                let mut to = |device: aoto_core::ParamHome| {
                    let set = Command::DeviceSetParam {
                        track: 1.into(),
                        device,
                        param,
                        value,
                    };
                    session.dispatch(&set).is_ok()
                };
                let device = to(device.into());
                let pad = to(aoto_core::PadRef::Position(1).into());
                assert!(on_a_device || !device, "{param}");
                assert!(on_a_pad || !pad, "{param}");
                assert!(!(on_a_device && on_a_pad) || device == pad, "{param}");
                device || pad
            };
            assert!(set(parameter.default), "{param}: 既定値が通りません");
            match parameter.range {
                aoto_core::Range::Number { min, max, off, .. } => {
                    assert!(
                        set(min.into()) && set(max.into()),
                        "{param}: 端が通りません"
                    );
                    let (below, above) = (min - (max - min) / 1024.0, max + (max - min) / 1024.0);
                    assert!(!set(above.into()), "{param}: {above} が通ります");
                    assert_eq!(set(below.into()), off == Some(below), "{param}: {below}");
                    assert!(!set(f32::NAN.into()), "{param}: NaN が通ります");
                    if let Some(off) = off {
                        assert!(set(off.into()), "{param}: オフの値が通りません");
                    }
                }
                aoto_core::Range::Choice { choices } => {
                    assert!(choices.iter().all(|choice| set(*choice)), "{param}");
                    assert!(!set(0.0.into()), "{param}: 数が通ります");
                }
            }
        }
    }

    /// ストリップとマスターの値も同じ: ヘルプ・コマンドの検査・`show` の一覧が、表 1 つから来る。
    /// ヘルプに書いてある遅れは、エンジンの遅れ (書き写した数が、古くならないように)。
    #[test]
    fn the_help_tells_the_latency_of_the_saturator() {
        let mut cli = command();
        let sub = cli.find_subcommand_mut("device-insert").expect("command");
        let help = sub.render_long_help().to_string();
        let latency = aoto_engine::chain::latency(
            aoto_core::DeviceKind::Saturator,
            aoto_core::SampleRate::clamped(48_000),
        )
        .get();
        let expected = format!("音が {latency} フレーム遅れる");
        assert!(
            help.contains(&expected),
            "「{expected}」がありません:\n{help}"
        );
    }

    #[test]
    fn the_help_validation_and_show_agree_on_every_mix_parameter() {
        let mut sub = command();
        let help = sub.find_subcommand_mut("track-set-mix").expect("command");
        let help = help.render_long_help().to_string();
        let mut session = aoto_core::Session::default();
        let name = "T".to_owned();
        session.dispatch(&Command::TrackAdd { name }).expect("add");
        let shown = serde_json::to_value(session.view()).expect("view");
        for (index, param) in MixParam::ALL.into_iter().enumerate() {
            let row = param.descriptor();
            assert_eq!(
                shown["mix_parameters"][index],
                serde_json::to_value(row).expect("json")
            );
            let line = help
                .lines()
                .find(|line| line.split_whitespace().next() == Some(param.name()));
            let line = line.unwrap_or_else(|| panic!("{param} がヘルプにありません:\n{help}"));
            let (min, max, unit) = (row.min, row.max, row.unit.suffix());
            let end = format!("between {min} and {max}{unit}. default {}", row.default);
            assert!(line.ends_with(&end), "{line}");
            let mut set = |value: f32| {
                let track = 1.into();
                let set = Command::TrackSetMix {
                    track,
                    param,
                    value,
                };
                let accepted = session.dispatch(&set).is_ok();
                if row.master {
                    let master = Command::MasterSetVolume { volume_db: value };
                    assert_eq!(session.dispatch(&master).is_ok(), accepted, "{value}");
                }
                accepted
            };
            assert!(set(min) && set(max) && set(row.default), "{param}");
            for outside in [min - 0.01, max + 0.01, f32::NAN, f32::INFINITY] {
                assert!(!set(outside), "{param}: {outside} が通ります");
            }
        }
        assert_eq!(shown["mix_parameters"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn the_help_validation_and_show_agree_on_every_clip_parameter() {
        let mut sub = command();
        let help = sub.find_subcommand_mut("clip-set-sound").expect("command");
        let help = help.render_long_help().to_string();
        let mut session = aoto_core::Session::default();
        for command in [
            Command::AudioTrackAdd {
                name: "T".to_owned(),
            },
            Command::SceneAdd {
                name: "A".to_owned(),
            },
            Command::AssetAdd {
                source: Box::new(aoto_core::AssetSource {
                    name: "a.wav".to_owned(),
                    content: aoto_core::Identity::from_digest(1_000, [1; 32]),
                    channels: 1,
                    sample_rate: 48_000,
                    frames: 100,
                }),
            },
            Command::ClipSetAudio {
                track: 1.into(),
                scene: 1.into(),
                asset: 1.into(),
                name: None,
            },
        ] {
            session.dispatch(&command).expect("build");
        }
        let shown = serde_json::to_value(session.view()).expect("view");
        for (index, param) in ClipParam::ALL.into_iter().enumerate() {
            let row = param.descriptor();
            assert_eq!(
                shown["clip_parameters"][index],
                serde_json::to_value(row).expect("json")
            );
            let line = help
                .lines()
                .find(|line| line.split_whitespace().next() == Some(param.name()));
            let line = line.unwrap_or_else(|| panic!("{param} がヘルプにありません:\n{help}"));
            let (min, max, unit) = (row.min, row.max, row.unit.suffix());
            let end = format!("between {min} and {max}{unit}. default {}", row.default);
            assert!(line.ends_with(&end), "{line}");
            let mut set = |value: f32| {
                let set = Command::ClipSetSound {
                    track: 1.into(),
                    scene: 1.into(),
                    param,
                    value,
                };
                session.dispatch(&set).is_ok()
            };
            assert!(set(min) && set(max) && set(row.default), "{param}");
            for outside in [min - 0.01, max + 0.01, f32::NAN, f32::INFINITY] {
                assert!(!set(outside), "{param}: {outside} が通ります");
            }
        }
        let count = shown["clip_parameters"].as_array().map(Vec::len);
        assert_eq!(count, Some(ClipParam::ALL.len()));
    }

    #[test]
    fn subcommands_map_to_core_commands() {
        assert_eq!(
            parse(&["clip-launch", "2", "3"]),
            Action::Command(Command::ClipLaunch {
                track: 2.into(),
                scene: 3.into()
            })
        );
        assert_eq!(
            parse(&["device-set-param", "1", "5", "gain_db", "-6.5"]),
            Action::Command(Command::tune(1, ParamId::GainDb, -6.5))
        );
        assert_eq!(
            parse(&["device-set-param", "2", "1", "instrument", "kick"]),
            Action::Command(Command::tune(
                2,
                ParamId::Instrument,
                aoto_core::Instrument::Kick
            ))
        );
        assert_eq!(
            parse(&["device-set-param", "1", "4", "filter", "highpass"]),
            Action::Command(Command::tune(
                1,
                ParamId::Filter,
                aoto_core::Filter::Highpass
            ))
        );
        assert_eq!(parse(&["undo"]), Action::Command(Command::Undo));
    }

    /// 子プロセスを作ることと、フォルダを押さえること (使われていない音声ファイルの隔離、録音のテイク) を、重ねない。
    ///
    /// 子プロセスは、作られてから exec までのあいだ、このプロセスが開いているものをすべて持つ。フォルダの押さえ (`flock`) も
    /// そのひとつなので、重なると、隔離は「ほかの aoto が開いている」、録音は「テイクはまだ書いている途中」と断られる。アプリと CLI は子プロセスを作らない。
    pub(crate) fn without_children() -> std::sync::MutexGuard<'static, ()> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        ONE.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// ターミナルに貼り付けたときと同じように、シェル (`bash`。`$'…'` は zsh と同じに読む) に行を語へ分けさせる。
    fn shell_words(line: &str) -> Vec<String> {
        let _alone = without_children();
        let output = std::process::Command::new("bash")
            .args(["-c", &format!("printf '%s\\0' {line}")])
            .output()
            .expect("run bash");
        assert!(output.status.success(), "bash could not read: {line}");
        String::from_utf8(output.stdout)
            .expect("utf-8")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect()
    }

    /// 画面の下に出る行 (apps/desktop/src/logic/cli.ts が作る) を、そのまま実行したときにアプリへ届く依頼。
    fn request_from_line(line: &str) -> Request {
        let words = shell_words(line);
        assert_eq!(
            words.first().map(String::as_str),
            Some("aoto"),
            "`aoto` で始まっていません: {line}"
        );
        let cli = Cli::try_parse_from(&words).unwrap_or_else(|error| {
            panic!(
                "画面に出る行を CLI が読めません: {line}\n{error}\n\
                 apps/desktop/src/logic/cli.ts の POSITIONALS (引数の並び) を \
                 crates/aoto-core/src/command.rs の項目の順に合わせ、\
                 apps/desktop で `npx vitest run -u src/logic/cli.test.ts` を実行してください。"
            )
        });
        assert!(
            cli.live,
            "--live がありません (プロジェクトファイルを書き換えてしまいます): {line}"
        );
        absolute_paths(request(&cli, std::io::empty()).expect("request")).expect("request")
    }

    #[test]
    fn every_line_the_gui_shows_reproduces_its_request() {
        const FIX: &str = "apps/desktop/src/logic/cli.ts (行を作る関数) を直すか、\
            apps/desktop/src/logic/cli.test.ts の EXAMPLES に例を足して、\
            apps/desktop で `npx vitest run -u src/logic/cli.test.ts` を実行してください \
            (crates/aoto-cli/fixtures/gui-cli-lines.json が書き直されます)。";
        let entries: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../fixtures/gui-cli-lines.json")).expect("fixture");
        let mut seen = std::collections::BTreeSet::new();
        for entry in entries {
            let line = entry["line"].as_str().expect("line");
            let request: Request = serde_json::from_value(entry["request"].clone())
                .unwrap_or_else(|error| panic!("{line}: 依頼として読めません: {error}\n{FIX}"));
            assert_eq!(
                request_from_line(line),
                request,
                "画面に出る行を実行しても、画面の操作と同じ依頼になりません: {line}\n{FIX}"
            );
            let name = match &entry["request"]["command"]["type"] {
                serde_json::Value::String(kind) => kind.replace('_', "-"),
                _ if entry["request"]["op"] == "export" => "render".to_owned(),
                _ if entry["request"]["into"]["type"] == "sliced" => "sound-slice".to_owned(),
                _ => entry["request"]["op"]
                    .as_str()
                    .expect("op")
                    .replace('_', "-"),
            };
            seen.insert(name);
        }
        let missing: Vec<String> = Cli::command()
            .get_subcommands()
            .map(|sub| sub.get_name().to_owned())
            .filter(|name| !seen.contains(name))
            .collect();
        assert!(
            missing.is_empty(),
            "画面に出る行の例が無いサブコマンドがあります: {missing:?}\n{FIX}"
        );
    }

    #[test]
    fn file_actions_need_the_running_app() {
        assert_eq!(
            parse(&["save"]),
            Action::File(FileAction::Save {
                path: None,
                overwrite: None
            })
        );
        // 上書きは、置き換える版の指紋を書く。「何があっても」という書き方はない。
        let identity = format!("sha256:{}:1234", "ab".repeat(32));
        assert_eq!(
            parse(&["save", "--overwrite", &identity, "song.aoto"]),
            Action::File(FileAction::Save {
                path: Some(PathBuf::from("song.aoto")),
                overwrite: Some(FileIdentity {
                    bytes: 1234,
                    sha256: "ab".repeat(32)
                })
            })
        );
        for bad in [
            &["save", "--overwrite"][..],
            &["save", "song.aoto", "--overwrite"],
            &["save", "--overwrite", "yes", "song.aoto"],
            &["save", "--overwrite", "sha256:abc:1", "song.aoto"],
        ] {
            let args = std::iter::once("aoto").chain(bad.iter().copied());
            assert!(Cli::try_parse_from(args).is_err(), "{bad:?}");
        }
        assert_eq!(
            parse(&["open", "song.aoto"]),
            Action::File(FileAction::Open {
                path: PathBuf::from("song.aoto")
            })
        );
        let path = std::env::temp_dir().join(format!("aoto-nolive-{}.aoto", std::process::id()));
        assert_eq!(
            parse(&["quit"]),
            Action::File(FileAction::Quit { discard: false })
        );
        assert_eq!(
            parse(&["quit", "--discard"]),
            Action::File(FileAction::Quit { discard: true })
        );
        for args in [
            &["new"][..],
            &["save", "x.aoto"],
            &["open", "x.aoto"],
            &["quit"],
            &["quit", "--discard"],
        ] {
            let cli = Cli {
                project: path.clone(),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(args),
            };
            let error = run(&cli).expect_err("needs --live").to_string();
            assert!(error.contains("--live"), "{error}");
        }
        assert!(!path.exists());
    }

    #[test]
    fn render_writes_a_float_wav_and_reports_levels() {
        let dir = std::env::temp_dir();
        let project = dir.join(format!("aoto-render-{}.aoto", std::process::id()));
        let wav = dir.join(format!("aoto-render-{}.wav", std::process::id()));
        let _ = std::fs::remove_file(&project);
        let cli = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["scene-add", "Drop"])).expect("scene");
        run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
        run(&cli(&["note-add", "1", "1", "41", "0", "2"])).expect("note");
        let wav_arg = wav.to_string_lossy().into_owned();
        let saved = std::fs::read(&project).expect("project");

        // ファイルは何が鳴っているかを持たないので、何を鳴らすかを言わない書き出しは断る。
        let error = run(&cli(&["render", &wav_arg, "--bars", "1"]))
            .expect_err("nothing to play")
            .to_string();
        assert!(
            error.contains("--scene <SCENE>") && error.contains("--clip <TRACK> <SCENE>"),
            "{error}"
        );
        assert!(!wav.exists());
        for bad in [
            &["--scene", "2"][..],
            &["--clip", "2", "1"],
            &["--clip", "1", "clip:999"],
            &["--clip", "x", "1"],
        ] {
            let args = [&["render", &wav_arg][..], bad].concat();
            assert!(run(&cli(&args)).is_err(), "{bad:?}");
            assert!(!wav.exists(), "{bad:?}");
        }

        let stats =
            run(&cli(&["render", &wav_arg, "--bars", "1", "--scene", "1"])).expect("render");
        let bytes = std::fs::read(&wav).expect("wav");
        // クリップを 1 つずつ指しても、ID で指しても、同じ音。書き出しはファイルを変えない。
        let clip = serde_json::from_str::<serde_json::Value>(&run(&cli(&["show"])).expect("show"))
            .expect("json")["tracks"][0]["clips"][0]["id"]
            .as_u64()
            .expect("clip id");
        for same in [
            &["--clip", "1", "1"][..],
            &["--clip", "1", &format!("clip:{clip}")],
            &["--scene", "id:7", "--clip", "id:1", "id:7"],
        ] {
            let args = [&["render", &wav_arg, "--bars", "1"][..], same].concat();
            assert_eq!(run(&cli(&args)).expect("render"), stats, "{same:?}");
            assert_eq!(std::fs::read(&wav).expect("wav"), bytes, "{same:?}");
        }
        assert_eq!(std::fs::read(&project).expect("project"), saved);
        for (format, bits) in [("f32", 32u16), ("i24", 24), ("i16", 16)] {
            let levels = run(&cli(&[
                "render", &wav_arg, "--bars", "1", "--scene", "1", "--format", format,
            ]))
            .unwrap();
            assert_eq!(levels, stats);
            let encoded = std::fs::read(&wav).unwrap();
            assert_eq!(&encoded[34..36], &bits.to_le_bytes());
            assert_eq!(encoded.len(), 44 + 96_000 * 2 * usize::from(bits / 8));
            if format == "f32" {
                assert!(encoded == bytes);
            }
        }
        let _ = std::fs::remove_file(&project);
        let _ = std::fs::remove_file(&wav);
        // 120 BPM の 1 小節 = 2 秒 = 96000 フレーム
        assert_eq!(bytes.len(), 44 + 96_000 * 8);
        assert_eq!(&bytes[..4], b"RIFF");
        assert!(
            stats.contains("\"frames\": 96000") && stats.contains("peak_db"),
            "{stats}"
        );
        assert!(!stats.contains("\"peak_db\": null"), "{stats}");
    }

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("aoto-{name}-{}", std::process::id()))
    }

    fn live(args: &[&str]) -> Cli {
        Cli {
            project: PathBuf::from("project.aoto"),
            live: true,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        }
    }

    /// `project` を開いた、本物のアプリ (音声デバイスは持たない)。
    fn app_with(name: &str, project: &Path) -> parity::LiveApp {
        let app = parity::LiveApp::start(temp(name).with_extension("sock"));
        let open = Request::Open {
            path: project.to_owned(),
            expected: Expected::NOTHING,
        };
        app.app.lock().expect("lock").execute(&open).expect("open");
        app
    }

    /// `project` を開いたアプリの答え (何も鳴っていない)。
    fn opened(project: &Path) -> Answer {
        Answer {
            playhead: aoto_ipc::Playhead::AT_START,
            reductions: Vec::new(),
            aftermath: aoto_core::Aftermath::default(),
            view: aoto_app::execute_on_file(project, &Request::Show).expect("load"),
            path: Some(project.to_owned()),
            dirty: false,
            document: DocumentId::named(b"mock"),
            sequence: 0,
            recovery: Vec::new(),
            recovery_bytes: 0,
            protection: aoto_ipc::Protection::Protected,
            recovered: None,
            audio: None,
            job: None,
            started: None,
            files: Box::default(),
        }
    }

    /// 録音の答えを、録音の進みの順に返すアプリ。
    fn follow(
        states: &[Option<RecordState>],
        until: Until,
        last: Option<&serde_json::Value>,
    ) -> Followed {
        let project = temp("follow-take");
        let mut answers: std::collections::VecDeque<Answer> = states
            .iter()
            .map(|state| {
                let mut answer = opened(&project);
                answer.files.recording = state.map(|state| {
                    serde_json::from_value(serde_json::json!({
                        "take": "00000000000000a1.0", "state": state, "document": "00000000000000a1.0",
                        "track": 1, "scene": 1, "sample_rate": 48_000, "channels": 1, "frames": 0,
                    }))
                    .expect("a recording")
                });
                if state.is_none() {
                    let last = last.cloned().map(serde_json::from_value);
                    answer.files.take = last.map(|last| Box::new(last.expect("a result")));
                }
                answer
            })
            .collect();
        let first = answers.pop_front().expect("an answer");
        let answers = std::cell::RefCell::new(answers);
        let ask = |request: &Request| {
            assert!(
                matches!(request, Request::TakeStatus { take } if take == "00000000000000a1.0"),
                "結果は、名前で尋ねる: {request:?}"
            );
            answers.borrow_mut().pop_front().ok_or_else(|| {
                let source = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
                CliError::AppUnreachable {
                    path: PathBuf::from("/gone"),
                    elsewhere: Vec::new(),
                    source: source.into(),
                }
            })
        };
        let mut lines = Vec::new();
        let mut progress = |now: Progress| lines.push(now.text());
        let answer = follow_take(&ask, first, &mut progress, until);
        let left = answers.borrow().len();
        Followed {
            answer,
            lines,
            left,
        }
    }

    struct Followed {
        answer: Result<Answer, CliError>,
        lines: Vec<String>,
        /// 尋ねずに残った答えの数。
        left: usize,
    }

    /// `record-start` は、入力が届き始めるまで。`record-stop` は、行き先が決まるまで。
    #[test]
    fn a_recording_is_followed_until_it_can_start_or_has_ended() {
        use RecordState::{Finishing, Opening, Publishing, Waiting};
        let result = |frames: u64, refusal: bool| {
            let mut result = serde_json::json!({
                "take": "00000000000000a1.0", "fate": { "state": "nothing" }, "frames": frames,
                "sample_rate": 48_000, "summary": null, "gaps": [],
            });
            if refusal {
                result["refusal"] =
                    serde_json::json!({ "reason": "input_lost", "message": "gone" });
            }
            result
        };
        let begins = [Some(Opening), Some(Opening), Some(Waiting), None];
        let started = follow(&begins, Until::Begun, None);
        let recording = started.answer.expect("started").files.recording;
        assert_eq!(recording.expect("recording").state, Waiting);
        assert_eq!((started.lines.len(), started.left), (3, 1));
        assert_eq!(started.lines[2], Progress::Over.text());

        // 終わりかけは、始まったことにならない: 結果まで待って、断りを伝える。
        let refused = [Some(Opening), Some(Finishing), None];
        let refused = follow(&refused, Until::Begun, Some(&result(0, true)));
        assert!(matches!(
            refused.answer,
            Err(CliError::App(Failure::Audio { .. }))
        ));
        assert_eq!(refused.left, 0);
        // 始まる前に、ほかの人が終えた。
        let stopped = follow(
            &[Some(Opening), None],
            Until::Begun,
            Some(&result(0, false)),
        );
        assert!(matches!(
            stopped.answer,
            Err(CliError::App(Failure::Cancelled { .. }))
        ));

        let states = [Some(Finishing), Some(Publishing), None];
        let settled = |last: &serde_json::Value| follow(&states, Until::Settled, Some(last)).answer;
        let answer = settled(&result(480, true)).expect("音があれば、断りがあっても結果");
        assert_eq!(answer.files.take.expect("a result").frames, 480);
        // 何も録れずに断られたら、失敗。
        assert!(matches!(
            settled(&result(0, true)),
            Err(CliError::App(Failure::Audio { .. }))
        ));
        assert!(settled(&result(0, false)).is_ok());
    }

    /// 演奏を曲に並べられなかった `song-record-stop` は、成功に見えない。
    #[test]
    fn a_performance_that_could_not_be_laid_is_a_failure() {
        let mut answer = opened(&temp("not-laid"));
        let mut result = serde_json::json!({
            "turn": 1, "document": "00000000000000a1.0", "end": "asked", "from": 0.0, "to": 4.0,
            "placed": 0, "from_copies": 0, "left_out": 0, "knobs": 0, "changed": false, "revision": 0,
        });
        let mut with = |result: &serde_json::Value| {
            answer.files.song_recorded =
                Some(serde_json::from_value(result.clone()).expect("a result"));
            laid(answer.clone())
        };
        assert!(with(&result).is_ok());
        result["problem"] = "the song is full".into();
        let error = with(&result).expect_err("not laid");
        let (line, code) = failure_report(&error);
        assert_eq!(code, EXIT_FAILED);
        let line: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(line["kind"], "not_laid");
        assert!(line["error"].to_string().contains("the song is full"));
    }

    /// 結果を聞けなかったら、「分からない」(終了コード 3) と、どの録音かを言う。別の録音の結果で済ませない。
    #[test]
    fn a_recording_whose_end_was_not_heard_is_unknown_and_named() {
        let unknown = |answer: Result<Answer, CliError>| {
            let error = answer.expect_err("分からないはず");
            let (line, code) = failure_report(&error);
            assert_eq!(code, EXIT_OUTCOME_UNKNOWN, "{line}");
            assert!(line.contains("00000000000000a1.0"), "{line}");
            assert!(line.contains("take-list"), "{line}");
        };
        let states = [Some(RecordState::Finishing), Some(RecordState::Publishing)];
        unknown(follow(&states, Until::Settled, None).answer);

        // アプリは動いているが、もう忘れている。最初の答えにあるのは、別の録音の結果。
        let mut first = opened(&temp("forgotten-take"));
        first.files.recording = Some(
            serde_json::from_value(serde_json::json!({
                "take": "00000000000000a1.0", "state": "finishing", "document": "00000000000000a1.0",
                "track": 1, "scene": 1, "sample_rate": 48_000, "channels": 1, "frames": 0,
            }))
            .expect("a recording"),
        );
        let other = serde_json::json!({
            "take": "00000000000000b2.0", "fate": { "state": "nothing" }, "frames": 0,
            "sample_rate": 48_000, "summary": null, "gaps": [],
        });
        first.files.take = Some(serde_json::from_value(other).expect("a result"));
        let ask = |_: &Request| {
            Err(CliError::App(Failure::NoSuchTake {
                message: String::new(),
            }))
        };
        unknown(follow_take(&ask, first, &mut |_| (), Until::Settled));
    }

    /// `asset-import --track --scene` は、参照とクリップを 1 つの編集で足す。空でないスロットなら、参照も足さない。
    #[test]
    fn an_import_can_fill_an_empty_slot_in_one_step() {
        let dir = temp("import-slot");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("song.aoto");
        let file = std::fs::File::create(dir.join("tone.wav")).expect("create");
        let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
        writer.write(&[0.5; 100]).expect("write");
        writer.finish().expect("finish");
        let run = |args: &[&str]| {
            let line = Cli {
                project: project.clone(),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(args),
            };
            let output = run(&line).map_err(|error| error.to_string())?;
            serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
        };
        run(&["audio-track-add", "Loops"]).expect("track");
        run(&["scene-add", "A"]).expect("scene");
        let tone = dir.join("tone.wav").to_string_lossy().into_owned();
        let import = ["asset-import", &*tone, "--track", "1", "--scene", "1"];
        let placed = run(&import).expect("import");
        let clip = &placed["tracks"][0]["clips"][0];
        assert_eq!(clip["audio"]["asset"], placed["assets"][0]["id"]);
        let refused = run(&import).expect_err("the slot is taken");
        assert!(refused.contains("already"), "{refused}");
        assert_eq!(run(&["show"]).expect("show")["assets"], placed["assets"]);
        let undone = run(&["undo"]).expect("undo");
        assert!(undone["assets"].is_null(), "{undone}");
        assert!(undone["tracks"][0]["clips"][0].is_null(), "{undone}");
        for half in ["--track", "--scene"] {
            let line = ["aoto", "asset-import", &*tone, half, "1"];
            assert!(Cli::try_parse_from(line).is_err(), "{half}");
        }
    }

    /// `--new-track` と `--sampler` も、1 つの編集。行き先は 1 つしか書けない。
    #[test]
    fn an_import_can_fill_a_new_track_or_a_sampler_in_one_step() {
        let dir = temp("import-into");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("song.aoto");
        let file = std::fs::File::create(dir.join("Break 1.wav")).expect("create");
        let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
        writer.write(&[0.5; 100]).expect("write");
        writer.finish().expect("finish");
        let run = |args: &[&str]| {
            let line = Cli {
                project: project.clone(),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(args),
            };
            let output = run(&line).map_err(|error| error.to_string())?;
            serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
        };
        run(&["track-add", "Synth"]).expect("track");
        let before = run(&["scene-add", "A"]).expect("scene");
        let tone = dir.join("Break 1.wav").to_string_lossy().into_owned();
        let placed = run(&["asset-import", &*tone, "--new-track", "--scene", "1"]);
        let placed = placed.expect("a new track");
        let (asset, track) = (&placed["assets"][0]["id"], &placed["tracks"][1]);
        assert_eq!(track["name"], "Break 1");
        assert_eq!(&track["clips"][0]["audio"]["asset"], asset);
        assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

        let sampled = run(&["asset-import", &*tone, "--sampler", "1"]).expect("a sampler");
        let devices = sampled["tracks"][0]["devices"].as_array().expect("devices");
        let own = devices.iter().find(|own| own["kind"] == "instrument");
        let own = own.expect("the instrument");
        assert_eq!(own["instrument"], "sampler");
        assert_eq!(own["sample"], sampled["assets"][0]["id"]);
        assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

        let hit = run(&["asset-import", &*tone, "--drums", "1", "--note", "38"]).expect("a pad");
        let pad = &hit["tracks"][0]["pads"][0];
        assert_eq!(
            (&pad["note"], &pad["name"]),
            (&38.into(), &"Break 1.wav".into())
        );
        assert_eq!(pad["sample"], hit["assets"][0]["id"]);
        let again = run(&["asset-import", &*tone, "--drums", "1", "--pad", "1"]).expect("a pad");
        assert_eq!(
            again["tracks"][0]["pads"][0]["sample"],
            again["assets"][1]["id"]
        );
        // ファイルに対しては、鳴らす相手がいない。
        let error = run(&["pad-play", "1", "1"]).expect_err("needs the app");
        assert!(error.contains("--live"), "{error}");
        run(&["undo"]).expect("undo");
        assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

        for wrong in [
            &["--drums", "1"][..],
            &["--note", "38"],
            &["--pad", "1"],
            &["--drums", "1", "--pad", "1", "--note", "38"],
            &["--drums", "1", "--note", "38", "--sampler", "1"],
            &["--drums", "1", "--note", "38", "--scene", "1"],
            &["--new-track"],
            &["--new-track", "--track", "1", "--scene", "1"],
            &["--sampler", "1", "--scene", "1"],
            &["--sampler", "1", "--track", "1", "--scene", "1"],
            &["--sampler", "1", "--new-track", "--scene", "1"],
        ] {
            let line = ["aoto", "asset-import", &*tone];
            let line = line.iter().chain(wrong);
            assert!(Cli::try_parse_from(line).is_err(), "{wrong:?}");
        }
        let mut help = command();
        let help = help.find_subcommand_mut("asset-import").expect("it");
        let help = help.render_long_help().to_string();
        assert!(
            help.contains("トラックの音源はサンプラーに替わり"),
            "{help}"
        );
    }

    /// `assets-import` は、いくつものファイルを 1 つの編集で入れ、FILE の順に、どこへ入ったかを答える。行き先は 1 つしか書けない。
    #[test]
    fn several_files_are_imported_in_one_step() {
        let dir = temp("import-several");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("song.aoto");
        let sound = |name: &str, level: f32| {
            let file = std::fs::File::create(dir.join(name)).expect("create");
            let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
            writer.write(&[level; 100]).expect("write");
            writer.finish().expect("finish");
            dir.join(name).to_string_lossy().into_owned()
        };
        let (kick, hat) = (sound("Kick.wav", 0.5), sound("Hat.wav", 0.25));
        let run = |args: &[&str]| {
            let line = Cli {
                project: project.clone(),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(args),
            };
            let output = run(&line).map_err(|error| error.to_string())?;
            serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
        };
        run(&["audio-track-add", "Loops"]).expect("track");
        run(&["track-add", "Drums"]).expect("track");
        run(&["scene-add", "A"]).expect("scene");
        let before = run(&["scene-add", "B"]).expect("scene");

        let placed = run(&["assets-import", &kick, &hat, "--track", "1", "--scene", "1"]);
        let placed = placed.expect("two clips");
        for (at, name) in ["Kick.wav", "Hat.wav"].iter().enumerate() {
            assert_eq!(placed["assets"][at]["source"]["name"], *name);
            let landed = &placed["imported_together"][at];
            assert_eq!(landed["asset"], placed["assets"][at]["id"]);
            assert_eq!(landed["scene"], placed["scenes"][at]["id"]);
            let clip = &placed["tracks"][0]["clips"][at];
            assert_eq!(clip["audio"]["asset"], landed["asset"]);
        }
        assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

        let hit = run(&["assets-import", "--drums", "2", "--note", "36", &kick, &hat]);
        let hit = hit.expect("two pads");
        let pads = &hit["tracks"][1]["pads"];
        assert_eq!(
            (&pads[0]["note"], &pads[1]["note"]),
            (&36.into(), &37.into())
        );
        assert_eq!(run(&["undo"]).expect("undo")["tracks"], before["tracks"]);

        let refused = run(&["assets-import", &kick, "missing.wav"]).expect_err("no such file");
        assert!(
            refused.contains("1 of 2") && refused.contains("missing.wav"),
            "{refused}"
        );

        for wrong in [
            &["assets-import"][..],
            &["assets-import", "a.wav", "--track", "1"],
            &["assets-import", "a.wav", "--scene", "1"],
            &["assets-import", "a.wav", "--drums", "1"],
            &["assets-import", "a.wav", "--note", "36"],
            &[
                "assets-import",
                "a.wav",
                "--drums",
                "1",
                "--note",
                "36",
                "--track",
                "1",
                "--scene",
                "1",
            ],
        ] {
            let line = ["aoto"].iter().chain(wrong);
            assert!(Cli::try_parse_from(line).is_err(), "{wrong:?}");
        }
    }

    /// `sound-slice` は、アプリが動いていなくても、打音の頭を見つけて切る。Undo 1 回で戻る。
    #[test]
    fn a_sound_is_sliced_without_the_running_app() {
        let dir = temp("sound-slice");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let file = std::fs::File::create(dir.join("Break.wav")).expect("create");
        let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
        let hits = |at: usize| if at / 12_000 % 2 == 1 { 0.5 } else { 0.0 };
        let samples: Vec<f32> = (0..48_000).map(hits).collect();
        writer.write(&samples).expect("write");
        writer.finish().expect("finish");
        let run = |args: &[&str]| {
            let line = Cli {
                project: dir.join("song.aoto"),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(args),
            };
            let output = run(&line).map_err(|error| error.to_string())?;
            serde_json::from_str::<serde_json::Value>(&output).map_err(|error| error.to_string())
        };
        let before = run(&["scene-add", "A"]).expect("scene");
        let sound = dir.join("Break.wav").to_string_lossy().into_owned();
        // 鳴り始めと、12,000・24,000・36,000 フレームの段差。
        for (args, slices) in [
            (&["sound-slice", &*sound, "1"][..], 4),
            (&["sound-slice", &*sound, "1", "--grid", "1"], 2),
            (&["sound-slice", &*sound, "1", "--at", "9", "--at", "99"], 3),
        ] {
            let made = run(args).expect("a kit");
            let track = &made["tracks"][0];
            assert_eq!(track["name"], "Break (sliced)");
            assert_eq!(track["pads"].as_array().map(Vec::len), Some(slices));
            assert_eq!(made["imported"]["slices"], slices, "{made}");
            assert_eq!(made["imported"]["track"], track["id"]);
            let undone = run(&["undo"]).expect("undo");
            assert_eq!(undone["tracks"], before["tracks"]);
            assert_eq!(undone["assets"], before["assets"]);
        }
        let both = [
            "aoto",
            "sound-slice",
            &sound,
            "1",
            "--grid",
            "1",
            "--at",
            "9",
        ];
        assert!(Cli::try_parse_from(both).is_err());
    }

    /// 書き出しは、選んだサンプルを読んで鳴らす。起動中のアプリのものも、答えにあるフォルダから。読めなければ、無音で書き出し、
    /// どの音が鳴らないかを言う。
    #[test]
    fn a_render_plays_the_chosen_sample_and_names_the_ones_it_could_not_read() {
        let dir = temp("render-sample");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("song.aoto");
        let tone: Vec<f32> = (0..24_000).map(|n| (n as f32 * 0.05).sin() * 0.5).collect();
        let file = std::fs::File::create(dir.join("tone.wav")).expect("create");
        let mut writer = WavWriter::new(file, 1, 48_000, Format::F32).expect("format");
        writer.write(&tone).expect("write");
        writer.finish().expect("finish");
        let cli = |live: bool, args: &[&str]| Cli {
            project: project.clone(),
            live,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        let tone = dir.join("tone.wav").to_string_lossy().into_owned();
        for args in [
            &["track-add", "Keys"][..],
            &["scene-add", "A"],
            &["clip-set", "1", "1", "Riff"],
            &["note-add", "1", "1", "60", "0", "1"],
            &["asset-import", &tone],
            &["track-set-sample", "1", "1"],
        ] {
            run(&cli(false, args)).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        }
        let wav = dir.join("out.wav").to_string_lossy().into_owned();
        let render = ["render", &wav, "--bars", "1", "--scene", "1"];
        let json = |text: String| serde_json::from_str::<serde_json::Value>(&text).expect("json");
        let from_file = json(run(&cli(false, &render)).expect("render"));
        assert_eq!(from_file["samples"][0]["state"], "ready");
        let peak = from_file["peak_db"].as_f64().expect("a sound");
        assert!((-20.0..0.0).contains(&peak), "{peak}");
        let sound = std::fs::read(&wav).expect("wav");

        // 起動中のアプリに頼んでも、同じ。
        let folder = dir.join("song.aoto.assets");
        let app = app_with("render-sample", &project);
        let live = run_with(&cli(true, &render), &app.socket).expect("live render");
        assert_eq!(json(live), from_file);
        assert_eq!(std::fs::read(&wav).expect("wav"), sound);

        std::fs::remove_dir_all(&folder).expect("remove");
        let silent = json(run(&cli(false, &render)).expect("render"));
        assert_eq!(silent["samples"][0]["state"], "missing");
        assert!(silent["peak_db"].is_null());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 独立レビュー (#77): `aoto --project x.aoto render x.aoto --scene 3` が成功し、
    // プロジェクトが履歴ごと WAV に置き換わっていた。
    #[test]
    fn render_never_writes_over_the_project_it_renders() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../aoto-file/tests/fixtures/v3-history.aoto");
        let dir = temp("render-over");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).expect("dir");
        let project = dir.join("song.aoto");
        std::fs::copy(&fixture, &project).expect("copy");
        let saved = std::fs::read(&project).expect("read");
        let symlink = dir.join("symlink.wav");
        std::os::unix::fs::symlink(&project, &symlink).expect("symlink");
        let hard_link = dir.join("hard-link.wav");
        std::fs::hard_link(&project, &hard_link).expect("hard link");
        let roundabout = dir.join("sub").join("..").join("song.aoto");
        let elsewhere = dir.join("out.wav");

        let app = app_with("render-over", &project);
        let render = |is_live: bool, out: &Path| {
            let out = out.to_string_lossy();
            let args = ["render", &*out, "--scene", "3", "--bars", "0.01"];
            let cli = if is_live {
                live(&args)
            } else {
                Cli {
                    project: project.clone(),
                    live: false,
                    expected_revision: None,
                    expected_document: None,
                    gesture: None,
                    action: parse(&args),
                }
            };
            run_with(&cli, &app.socket)
        };
        for is_live in [false, true] {
            for out in [&project, &symlink, &hard_link, &roundabout] {
                let error = render(is_live, out)
                    .expect_err("プロジェクトの上に書き出しました")
                    .to_string();
                assert!(
                    error.contains("Choose another output file"),
                    "live {is_live}, {}: {error}",
                    out.display()
                );
                for file in [&project, &symlink, &hard_link] {
                    assert_eq!(
                        std::fs::read(file).expect("read"),
                        saved,
                        "live {is_live}: {} に書き出そうとして、{} が変わりました",
                        out.display(),
                        file.display()
                    );
                }
            }
            // ほかの場所へは書き出せる。プロジェクトは変わらない。
            render(is_live, &elsewhere).expect("render");
            assert_eq!(&std::fs::read(&elsewhere).expect("wav")[..4], b"RIFF");
            assert_eq!(std::fs::read(&project).expect("read"), saved);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 種が同じなら同じ演奏で、省けば 0。違う種は、別の演奏になる。
    #[test]
    fn render_takes_the_seed_of_the_follow_actions() {
        let dir = std::env::temp_dir().join(format!("aoto-render-seed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("seed.aoto");
        let wav = dir.join("seed.wav").to_string_lossy().into_owned();
        let cli = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        for args in [&["track-add", "Bass"][..], &["tempo-set", "240"]] {
            run(&cli(args)).expect("setup");
        }
        for (scene, pitch) in [("1", "36"), ("2", "48"), ("3", "60"), ("4", "72")] {
            for args in [
                &["scene-add", scene][..],
                &["clip-set", "1", scene, scene],
                &["clip-set-length", "1", scene, "1"],
                &["note-add", "1", scene, pitch, "0", "0.5"],
                &["clip-set-follow", "1", scene, "1", "loops", "any"],
            ] {
                run(&cli(args)).expect("setup");
            }
        }
        let render = |more: &[&str]| {
            let args = [&["render", &wav, "--scene", "1", "--bars", "4"][..], more].concat();
            run(&cli(&args)).expect("render");
            std::fs::read(&wav).expect("wav")
        };
        let plain = render(&[]);
        assert_eq!(render(&["--seed", "0"]), plain);
        let other = render(&["--seed", "7"]);
        assert_eq!(render(&["--seed", "7"]), other);
        assert!(other != plain, "別の種なのに、同じ演奏です");

        // 起動中のアプリで鳴っているものは、鳴っている演奏と同じになるよう、省けばアプリの種。渡せば、それ。
        // 場面を選んだ書き出しは、アプリが鳴らしているものとは別なので、アプリに頼んでも、省けば 0。
        let app = app_with("render-seed", &project);
        for command in [
            Command::FollowSetSeed { seed: 7 },
            Command::SceneLaunch { scene: 1.into() },
        ] {
            let mut app = app.app.lock().expect("lock");
            app.execute(&Request::dispatch(command)).expect("launch");
        }
        let live_render = |more: &[&str]| {
            let args = [&["render", &wav, "--bars", "4"][..], more].concat();
            run_with(&live(&args), &app.socket).expect("render");
            std::fs::read(&wav).expect("wav")
        };
        assert_eq!(live_render(&[]), other);
        assert_eq!(live_render(&["--seed", "0"]), plain);
        assert_eq!(live_render(&["--scene", "1"]), plain);
        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    #[test]
    fn render_launches_the_scene_first_and_then_each_clip_in_the_order_given() {
        // トラック 1 はシーン 1・2 に別々のクリップ、トラック 2 はシーン 1 だけ。
        const SETUP: [&[&str]; 10] = [
            &["track-add", "Bass"],
            &["track-add", "Lead"],
            &["scene-add", "A"],
            &["scene-add", "B"],
            &["clip-set", "1", "1", "a"],
            &["note-add", "1", "1", "41", "0", "2"],
            &["clip-set", "1", "2", "b"],
            &["note-add", "1", "2", "53", "0", "2"],
            &["clip-set", "2", "1", "c"],
            &["note-add", "2", "1", "60", "0", "2"],
        ];
        let project = temp("render-order").with_extension("aoto");
        let wav = temp("render-order").with_extension("wav");
        let _ = std::fs::remove_file(&project);
        let file = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        for args in SETUP {
            run(&file(args)).expect("setup");
        }
        let saved = std::fs::read(&project).expect("project");
        let wav_arg = wav.to_string_lossy().into_owned();
        let rendered = |cli: &dyn Fn(&[&str]) -> Cli, socket: &Path, selection: &[&str]| {
            let args = [&["render", &wav_arg, "--bars", "1"][..], selection].concat();
            run_with(&cli(&args), socket).unwrap_or_else(|error| panic!("{selection:?}: {error}"));
            std::fs::read(&wav).expect("wav")
        };
        let nowhere = temp("render-order-nowhere").with_extension("sock");
        let of = |selection: &[&str]| rendered(&file, &nowhere, selection);

        let scene_1 = of(&["--scene", "1"]);
        let scene_2 = of(&["--scene", "2"]);
        let bass_a = of(&["--clip", "1", "1"]);
        let lead = of(&["--clip", "2", "1"]);
        let distinct = [&scene_1, &scene_2, &bass_a, &lead];
        for (i, a) in distinct.iter().enumerate() {
            for b in distinct.iter().skip(i + 1) {
                assert_ne!(a, b, "別のものを鳴らしたのに、同じ音です");
            }
        }
        // シーン 2 の行にはトラック 1 のクリップしかない (トラック 2 は鳴らない)。
        assert_eq!(of(&["--clip", "1", "2"]), scene_2);
        // --clip は --scene のあと。書いた順には関係なく、そのトラックだけを置き換える。
        let b_and_lead = of(&["--clip", "1", "2", "--clip", "2", "1"]);
        assert_ne!(b_and_lead, scene_1);
        assert_ne!(b_and_lead, scene_2);
        assert_eq!(of(&["--scene", "1", "--clip", "1", "2"]), b_and_lead);
        assert_eq!(of(&["--clip", "1", "2", "--scene", "1"]), b_and_lead);
        assert_eq!(of(&["--scene", "2", "--clip", "2", "1"]), b_and_lead);
        // 同じトラックを 2 度指したら、あとのほう。
        assert_eq!(of(&["--clip", "1", "1", "--clip", "1", "2"]), scene_2);
        assert_eq!(of(&["--clip", "1", "2", "--clip", "1", "1"]), bass_a);
        assert_eq!(std::fs::read(&project).expect("project"), saved);
        // toggle のクリップも、シーンと同じものを指しても、止まらずに鳴る。
        run(&file(&["clip-set-launch-mode", "1", "1", "toggle"])).expect("toggle");
        assert_eq!(of(&["--scene", "1", "--clip", "1", "1"]), scene_1);

        // 起動中のアプリ (シーン 1 を再生中) に対して。
        run(&file(&["clip-set-launch-mode", "1", "1", "trigger"])).expect("trigger");
        let app = app_with("render-order", &project);
        let launch = Request::dispatch(Command::SceneLaunch { scene: 1.into() });
        let playing = app
            .app
            .lock()
            .expect("lock")
            .execute(&launch)
            .expect("launch");
        let on_app = |selection: &[&str]| rendered(&live, &app.socket, selection);
        // 指さなければ、いま鳴っているもの。
        assert_eq!(on_app(&[]), scene_1);
        // 指せば、それだけ (いま鳴っているものに重ねない)。ファイルに対するのと同じ音。
        assert_eq!(on_app(&["--scene", "2"]), scene_2);
        assert_eq!(on_app(&["--clip", "2", "1"]), lead);
        assert_eq!(on_app(&["--scene", "1", "--clip", "1", "2"]), b_and_lead);
        // アプリの再生は変えない。
        let now = app.app.lock().expect("lock").view();
        assert_eq!(
            (now.runtime, now.sequence),
            (playing.runtime, playing.sequence)
        );
        let _ = std::fs::remove_file(&project);
        let _ = std::fs::remove_file(&wav);
    }

    #[test]
    fn an_app_that_cannot_be_found_may_be_another_version() {
        let socket = temp("no-app").with_extension("sock");
        let _ = std::fs::remove_file(&socket);
        let error = run_with(&live(&["track-add", "Bass"]), &socket)
            .expect_err("no app")
            .to_string();
        for part in [
            "A different version of the app may be running",
            &format!(
                "IPC protocol {}",
                aoto_ipc::protocol_name(aoto_ipc::PROTOCOL_VERSION)
            ),
            &*socket.to_string_lossy(),
        ] {
            assert!(error.contains(part), "{error:?} lacks {part:?}");
        }
    }

    /// `dir` より下の、説明とスクリプト (.md / .sh / .yml)。
    fn documents(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("entry").path();
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                let skipped = ["target", "node_modules", "dist"].contains(&&*name)
                    || (name.starts_with('.') && name != ".github");
                if !skipped {
                    documents(&path, found);
                }
            } else if ["md", "sh", "yml"]
                .iter()
                .any(|ext| path.extension().is_some_and(|e| e == *ext))
            {
                found.push(path);
            }
        }
    }

    /// 曲の書き出しは、同じクリップを場面で起動した書き出しと、同じファイルになる。長さは最後の配置の終わりまでと `--tail`。
    #[test]
    fn render_song_plays_the_placements_to_their_end_and_the_tail() {
        let dir = std::env::temp_dir().join(format!("aoto-render-song-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("song.aoto");
        let wav = dir.join("song.wav").to_string_lossy().into_owned();
        let cli = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        // 120 BPM: 1 拍は 24,000 フレーム。
        for args in [
            &["track-add", "Bass"][..],
            &["scene-add", "A"],
            &["clip-set", "1", "1", "Riff"],
            &["note-add", "1", "1", "41", "0", "3.5"],
        ] {
            run(&cli(args)).expect("setup");
        }
        let render = |more: &[&str]| {
            let args = [&["render", &wav][..], more].concat();
            let said = run(&cli(&args))?;
            let said: serde_json::Value = serde_json::from_str(&said).expect("json");
            Ok::<_, CliError>((said, std::fs::read(&wav).expect("wav")))
        };
        let refused = |more: &[&str]| render(more).expect_err("refused").to_string();
        assert!(refused(&["--song"]).contains("arrange-add"));
        assert!(!Path::new(&wav).exists());

        run(&cli(&["arrange-add", "1", "1", "0", "--length", "8"])).expect("place");
        let (scene, launched) = render(&["--scene", "1", "--bars", "2"]).expect("scene");
        let (song, placed) = render(&["--song"]).expect("song");
        assert_eq!(song["frames"], 8 * 24_000);
        assert!(placed == launched, "場面の書き出しと違います");
        assert!(scene.get("cut_off_db").is_none() && song.get("cut_off_db").is_none());

        // 曲の時間の線は、曲の書き出しにだけ効く: 起動したクリップの書き出しは、1 ビットも変わらない。
        let line = ["1", "song", "track_mix/volume_db", "0:-60", "8:0"];
        run(&cli(&[&["envelope-set"][..], &line].concat())).expect("a line");
        let (lined, faded) = render(&["--song"]).expect("song");
        assert_eq!(lined["frames"], song["frames"]);
        let level = |own: &serde_json::Value| own["rms_db"].as_f64().expect("a level");
        assert!(level(&lined) < level(&song) - 6.0, "{lined} {song}");
        assert!(faded != placed);
        // つまみの値が聞こえないことを、`show` が言う。クリップの線ではないので、`clip` はない。
        let shown = run(&cli(&["show"])).expect("show");
        let shown: serde_json::Value = serde_json::from_str(&shown).expect("json");
        let driven = shown["driven"].as_array().expect("driven");
        assert_eq!(driven.len(), 1, "{shown}");
        assert_eq!(driven[0]["stored"], 0.0);
        assert!(driven[0].get("clip").is_none());
        // ステムにも、同じ線が入る。
        let folder = format!("{wav}-stems");
        let stems = run(&cli(&["render", &folder, "--song", "--stems"])).expect("stems");
        let stems: serde_json::Value = serde_json::from_str(&stems).expect("json");
        let own = &stems["stems"]["files"][0];
        assert!(level(own) < level(&song) - 6.0, "{own} {song}");
        let mix = std::fs::read(format!("{folder}/00 Master.wav")).expect("the mix");
        assert!(mix == faded);
        std::fs::remove_dir_all(&folder).expect("clean up");
        let (_, still) = render(&["--scene", "1", "--bars", "2"]).expect("scene");
        assert!(still == launched);
        run(&cli(&[
            "envelope-clear",
            "1",
            "song",
            "track_mix/volume_db",
        ]))
        .expect("clear");

        // ノートの途中で終わる曲: 終わりが半端なら、それを含むフレームまで。切れたことを知らせ、`--tail` で消える。
        run(&cli(&["arrange-trim", "1", "1", "0", "2.00001"])).expect("trim");
        let (cut, _) = render(&["--song"]).expect("song");
        assert_eq!(cut["frames"], 2 * 24_000 + 1);
        assert!(
            cut["cut_off_db"].as_f64().is_some_and(|db| db > -60.0),
            "{cut}"
        );
        let (whole, _) = render(&["--song", "--tail", "2"]).expect("tail");
        assert_eq!(whole["frames"], 2 * 24_000 + 1 + 96_000);
        assert!(whole.get("cut_off_db").is_none(), "{whole}");

        // 範囲は、全体の切り出し。つながる 2 つは、書き出しても、すき間も重なりもない (44 バイトの頭のうしろを比べる)。
        let sound = |more: &[&str]| render(more).expect("a range").1.split_off(44);
        let all = sound(&["--song"]);
        let parts = [
            sound(&["--song", "--to", "0.70001"]),
            sound(&["--song", "--from", "0.70001", "--to", "1:2"]),
            sound(&["--song", "--from", "1:2"]),
        ];
        assert!(parts.iter().all(|part| !part.is_empty()) && parts.concat() == all);

        // 鳴り終わるまで。範囲の終わりで切れるはずの音も、折り返す次の回も、同じところで止まる。
        let (rung, heard) = render(&["--song", "--to", "2", "--tail", "silent"]).expect("silent");
        assert!(rung.get("cut_off_db").is_none(), "{rung}");
        assert!(rung["frames"]
            .as_u64()
            .is_some_and(|own| (48_001..60_000).contains(&own)));
        let bars = ["--scene", "1", "--bars", "0.5", "--tail"];
        let bar = |tail| render(&[&bars[..], tail].concat()).expect("a bar");
        assert!(
            bar(&["silent"]).1 == heard,
            "起動したものと、曲で、終わりが違う"
        );
        let (cut, _) = bar(&["silent", "--tail-limit", "0.001"]);
        assert_eq!(cut["frames"], 48_000 + 48);
        assert!(cut["cut_off_db"].as_f64().is_some(), "{cut}");

        let before = std::fs::read(&wav).expect("wav");
        for tail in ["-1", "nan", "inf"] {
            assert!(
                refused(&["--song", &format!("--tail={tail}")]).contains("tail"),
                "{tail}"
            );
        }
        // 1 つの WAV に入らない長さは、何も書かずに断る (32-bit float のステレオ、48 kHz で 11,184.8 秒)。
        let long = refused(&["--song", "--tail", "11184"]);
        assert!(
            long.contains("11185.0 seconds") && long.contains("11184.8"),
            "{long}"
        );
        assert!(refused(&["--song", "--tail", "1e300"]).contains("4 GiB"));
        assert!(refused(&["--song", "--tail", "silent", "--tail-limit=-1"]).contains("tail"));
        assert!(refused(&["--song", "--tail", "1", "--tail-limit", "1"]).contains("silent"));
        assert!(refused(&["--song", "--from", "3"]).contains("starts at 3 and ends at 2"));
        assert!(refused(&["--song", "--from", "1", "--to", "1"]).contains("empty"));
        assert!(refused(&["--song", "--from=-1"]).contains("position"));
        assert_eq!(std::fs::read(&wav).expect("wav"), before);
        // 曲と、起動するものは、一緒には頼めない。
        for more in [
            &["--song", "--scene", "1"][..],
            &["--song", "--clip", "1", "1"],
            &["--song", "--bars", "1"],
            &["--song", "--seed", "1"],
            &["--scene", "1", "--from", "1"],
            &["--scene", "1", "--to", "1"],
            &["--from", "1"],
            &["--song", "--tail", "quiet"],
        ] {
            let args = [&["aoto", "render", "out.wav"][..], more].concat();
            assert!(Cli::try_parse_from(args).is_err(), "{more:?}");
        }
        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    /// 書かれるバイト列は、エンジンの出す音をそのまま符号化したものと、どの形式でも同じ。0 dB を超える値も残る。
    #[test]
    fn a_rendered_file_holds_exactly_what_the_engine_plays() {
        use aoto_engine::{render_blocks, Export};
        let dir = temp("render-bytes");
        std::fs::create_dir_all(&dir).expect("dir");
        let project = dir.join("loud.aoto");
        let cli = |args: &[&str]| Cli {
            project: project.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        for args in [
            &["track-add", "Bass"][..],
            &["scene-add", "A"],
            &["clip-set", "1", "1", "Riff"],
            &["note-add", "1", "1", "41", "0", "3.5"],
            &["track-set-mix", "1", "volume_db", "6"],
            &["device-insert", "1", "2", "gain"],
            &["device-set-param", "1", "2", "gain_db", "24"],
        ] {
            run(&cli(args)).expect("setup");
        }
        let session = aoto_file::load(&project).expect("load");
        let launched = [aoto_core::Launch::Scene(1.into())];
        let runtime = aoto_core::Runtime::launching(session.project(), &launched).expect("launch");
        for (name, format) in [
            ("f32", Format::F32),
            ("i24", Format::I24),
            ("i16", Format::I16),
        ] {
            let mut own = std::io::Cursor::new(Vec::new());
            let mut writer = WavWriter::new(&mut own, 2, 44_100, format).expect("header");
            let write = |block: &[f32]| writer.write(block);
            // 120 BPM の 1.3 小節 = 2.6 秒。ブロックの区切りとは合わない長さ。
            let frames = 114_660;
            let (project, plain) = (session.project(), Export::PLAIN);
            let stats = render_blocks(project, &runtime, 44_100, frames, plain, write);
            assert!(stats.expect("render").samples_over_0db > 0);
            writer.finish().expect("finish");
            let wav = dir.join("out.wav");
            let args = [
                "render",
                &wav.to_string_lossy(),
                "--scene",
                "1",
                "--bars",
                "1.3",
            ];
            let args = [&args[..], &["--sample-rate", "44100", "--format", name]].concat();
            run(&cli(&args)).expect("render");
            assert!(
                std::fs::read(&wav).expect("wav") == own.into_inner(),
                "{name}"
            );
        }
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .expect("list")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        assert_eq!(names, [".loud.aoto.lock", "loud.aoto", "out.wav"]);
        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    /// 行に書かれた `aoto ... render ...` の例。`` `...` `` で囲んだものと、コードの行そのもの。
    /// `aoto render` とだけ書いたものは、名前を挙げただけなので除く。
    fn render_examples(line: &str) -> Vec<String> {
        let spans: Vec<&str> = if line.contains('`') {
            line.split('`').skip(1).step_by(2).collect()
        } else {
            vec![line]
        };
        spans
            .into_iter()
            .map(|span| span.split(" #").next().unwrap_or(span).trim())
            .filter(|span| {
                span.starts_with("aoto ")
                    && span.split_whitespace().any(|word| word == "render")
                    && *span != "aoto render"
            })
            .map(str::to_owned)
            .collect()
    }

    // 独立レビュー (#77): --scene / --clip が要るようになったあとも、README などに `aoto render out.wav` が残っていた。
    #[test]
    fn every_documented_render_line_says_what_to_play() {
        const FIX: &str = "ファイルに対する render は、何を鳴らすかを言わないと断られます。\
            例を `aoto render out.wav --scene 1` のように直してください \
            (置き換えてよい記号は <SCENE>・<TRACK>・<out.wav>)。";
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        documents(&root, &mut files);
        let mut with_examples = std::collections::BTreeSet::new();
        for file in files {
            let text = std::fs::read_to_string(&file).expect("read");
            let name = file
                .strip_prefix(&root)
                .expect("prefix")
                .to_string_lossy()
                .into_owned();
            for (number, line) in text.lines().enumerate() {
                for example in render_examples(line) {
                    let at = format!("{name}:{}: `{example}`", number + 1);
                    let words = example
                        .replace("<SCENE>", "1")
                        .replace("<TRACK>", "1")
                        .replace("<out.wav>", "out.wav");
                    let cli = Cli::try_parse_from(words.split_whitespace())
                        .unwrap_or_else(|error| panic!("{at} を CLI が読めません: {error}\n{FIX}"));
                    let Action::Render {
                        scene, clip, song, ..
                    } = &cli.action
                    else {
                        panic!("{at} は render ではありません");
                    };
                    assert!(
                        cli.live || *song || scene.is_some() || !clip.is_empty(),
                        "{at} は、何を鳴らすかを言っていません。\n{FIX}"
                    );
                    with_examples.insert(name.clone());
                }
            }
        }
        // 探し方が壊れて、何も見つけなくなっていないこと。
        for expected in [
            "CLAUDE.md",
            "README.md",
            ".github/pull_request_template.md",
            "scripts/check-pr-body.sh",
            "docs/development.md",
        ] {
            assert!(
                with_examples.contains(expected),
                "{expected} に render の例が見つかりません (見つけたのは {with_examples:?})"
            );
        }
    }

    #[test]
    fn playback_commands_are_refused_on_a_project_file_and_point_to_live_and_render() {
        let path = std::env::temp_dir().join(format!("aoto-playback-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cli = |args: &[&str]| Cli {
            project: path.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["scene-add", "Drop"])).expect("scene");
        run(&cli(&["clip-set", "1", "1", "Riff"])).expect("clip");
        let saved = std::fs::read(&path).expect("read");
        for args in [
            &["clip-launch", "1", "1"][..],
            &["scene-launch", "1"],
            &["track-stop", "1"],
            // 指したものがなくても、同じ理由で断る (ファイルを読む前に分かる)。
            &["scene-launch", "9"],
        ] {
            let error = run(&cli(args)).expect_err("refused").to_string();
            for part in [args[0], "--live", "aoto render", "--scene <SCENE>"] {
                assert!(error.contains(part), "{args:?}: {error:?} lacks {part:?}");
            }
            assert_eq!(std::fs::read(&path).expect("read"), saved, "{args:?}");
        }
        let _ = std::fs::remove_file(&path);

        // ファイルがまだなければ、作りもしない。
        assert!(run(&cli(&["scene-launch", "1"])).is_err());
        assert!(!path.exists());

        // --live なら、そのまま依頼になる。
        assert_eq!(
            request(&cli(&["--live", "scene-launch", "1"]), std::io::empty()).expect("request"),
            Request::Dispatch {
                command: Command::SceneLaunch { scene: 1.into() },
                expected: Expected::NOTHING,
                gesture: None,
            }
        );
    }

    /// `aoto` に続く語から、依頼を作る (`input` は標準入力)。
    fn request_of(args: &[&str], input: &str) -> Result<Request, String> {
        let cli = Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
            .map_err(|error| error.to_string())?;
        request(&cli, input.as_bytes()).map_err(|error| error.to_string())
    }

    #[test]
    fn batch_reads_its_commands_from_the_argument_or_from_standard_input() {
        const COMMANDS: &str = r#"[{"type":"track_add","name":"Bass"},
            {"type":"device_set_param","track":1,"device":5,"param":"gain_db","value":-6},
            {"type":"note_move","track":1,"scene":{"clip":15},"note":{"id":20},"pitch":60,"start":1.5}]"#;
        let expected = Request::Batch {
            commands: vec![
                Command::TrackAdd {
                    name: "Bass".to_owned(),
                },
                Command::tune(1, ParamId::GainDb, -6.0),
                Command::NoteMove {
                    track: 1.into(),
                    scene: "clip:15".parse().expect("clip id"),
                    note: "id:20".parse().expect("note id"),
                    pitch: 60,
                    start: 1.5,
                },
            ],
            expected: Expected::NOTHING,
            gesture: None,
        };
        assert_eq!(request_of(&["batch", COMMANDS], ""), Ok(expected.clone()));
        assert_eq!(request_of(&["batch"], COMMANDS), Ok(expected.clone()));
        assert_eq!(request_of(&["batch", "-"], COMMANDS), Ok(expected.clone()));
        // 引数があれば、標準入力は読まない。
        assert_eq!(
            request_of(&["batch", COMMANDS], "not json"),
            Ok(expected.clone())
        );
        let Request::Batch { commands, .. } = expected else {
            panic!("a batch")
        };
        assert_eq!(
            request_of(
                &[
                    "--expected-revision",
                    "7",
                    "--gesture",
                    "drag",
                    "batch",
                    COMMANDS
                ],
                ""
            ),
            Ok(Request::Batch {
                commands,
                expected: Expected::revision(7.into()),
                gesture: Some("drag".to_owned()),
            })
        );
        // 読めないものは、形の例つきで断る。
        for (argument, input) in [
            (Some("{}"), ""),
            (Some("[{\"type\":\"nope\"}]"), ""),
            (Some("[{\"type\":\"tempo_set\"}]"), ""),
            (None, ""),
            (Some("-"), "tempo-set 120"),
        ] {
            let args: Vec<&str> = std::iter::once("batch").chain(argument).collect();
            let error = request_of(&args, input).expect_err("not commands");
            assert!(
                error.contains("batch needs a JSON array of commands")
                    && error.contains("tempo_set"),
                "{args:?}: {error}"
            );
        }
    }

    #[test]
    fn a_gesture_goes_with_edits_only() {
        assert_eq!(
            request_of(&["--gesture", "tempo", "tempo-set", "140"], ""),
            Ok(Request::Dispatch {
                command: Command::TempoSet { bpm: 140.0 },
                expected: Expected::NOTHING,
                gesture: Some("tempo".to_owned()),
            })
        );
        // オプションは、サブコマンドのあとにも書ける。
        assert_eq!(
            request_of(&["tempo-set", "140", "--gesture", "tempo"], ""),
            request_of(&["--gesture", "tempo", "tempo-set", "140"], "")
        );
        for args in [
            &["--gesture", "k", "show"][..],
            &["--gesture", "k", "new"],
            &["--gesture", "k", "save"],
            &["--gesture", "k", "open", "a.aoto"],
            &["--gesture", "k", "render", "out.wav", "--scene", "1"],
        ] {
            let error = request_of(args, "").expect_err("nothing to merge");
            assert!(
                error.contains("--gesture goes with a command that edits"),
                "{args:?}: {error}"
            );
        }
    }

    #[test]
    fn on_a_file_a_batch_is_one_step_and_a_failing_one_leaves_the_file_alone() {
        let path = std::env::temp_dir().join(format!("aoto-batch-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let run_on_file = |args: &[&str]| {
            let mut cli = Cli::try_parse_from(std::iter::once("aoto").chain(args.iter().copied()))
                .expect("parse");
            cli.project.clone_from(&path);
            run(&cli)
        };
        let shown =
            |text: String| -> serde_json::Value { serde_json::from_str(&text).expect("json") };
        let made = run_on_file(&[
            "batch",
            r#"[{"type":"scene_add","name":"A"},{"type":"track_add","name":"Bass"},
                {"type":"clip_set","track":1,"scene":1,"name":"Line"},
                {"type":"note_add","track":1,"scene":1,"pitch":36,"start":0,"length":1}]"#,
        ])
        .expect("batch");
        let made = shown(made);
        assert_eq!(made["revision"], 1, "コマンド 4 つで、revision は 1 つ");
        assert_eq!(made["tracks"][0]["clips"][0]["notes"][0]["pitch"], 36);
        let saved = std::fs::read(&path).expect("read");

        // 3 つ目が通らない。何番目かを言って、ファイルはそのまま。
        let error = run_on_file(&[
            "batch",
            r#"[{"type":"tempo_set","bpm":90},{"type":"track_add","name":"Lead"},
                {"type":"track_remove","track":9}]"#,
        ])
        .expect_err("no track 9")
        .to_string();
        assert!(error.contains("command 3 of the batch"), "{error}");
        assert!(error.contains("nothing was changed"), "{error}");
        assert_eq!(std::fs::read(&path).expect("read"), saved);
        for refused in [
            "[]",
            r#"[{"type":"undo"}]"#,
            r#"[{"type":"scene_launch","scene":1}]"#,
        ] {
            assert!(run_on_file(&["batch", refused]).is_err(), "{refused}");
            assert_eq!(std::fs::read(&path).expect("read"), saved, "{refused}");
        }

        // Undo 1 回で、4 つとも戻る。
        let undone = shown(run_on_file(&["undo"]).expect("undo"));
        assert_eq!(undone["tracks"], serde_json::json!([]));
        assert_eq!(undone["scenes"], serde_json::json!([]));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_file_name(format!(
            ".{}.lock",
            path.file_name().and_then(|name| name.to_str()).expect("name")
        )));
    }

    #[test]
    fn selectors_are_a_number_or_an_id() {
        let track: aoto_core::TrackRef = "id:7".parse().expect("track id");
        assert_eq!(
            parse(&["track-remove", "id:7"]),
            Action::Command(Command::TrackRemove { track })
        );
        assert_eq!(
            parse(&["note-move", "2", "clip:15", "id:20", "60", "1.5"]),
            Action::Command(Command::NoteMove {
                track: 2.into(),
                scene: "clip:15".parse().expect("clip id"),
                note: "id:20".parse().expect("note id"),
                pitch: 60,
                start: 1.5,
            })
        );
        for bad in [
            &["track-remove", "0x1"][..],
            &["track-remove", "clip:1"],
            &["scene-launch", "clip:1"],
            &["clip-launch", "1", "id:"],
        ] {
            let error = Cli::try_parse_from(std::iter::once("aoto").chain(bad.iter().copied()))
                .expect_err("accepted")
                .to_string();
            assert!(error.contains("id:<n>"), "{error}");
        }
    }

    #[test]
    fn show_lists_the_devices_of_the_master_and_the_help_says_where_they_are() {
        let path = std::env::temp_dir().join(format!("aoto-master-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let run_with = |args: &[&str]| {
            run(&Cli {
                project: path.clone(),
                live: false,
                expected_revision: None,
                expected_document: None,
                gesture: None,
                action: parse(args),
            })
        };
        run_with(&["device-insert", "master", "1", "limiter"]).expect("insert");
        run_with(&[
            "device-set-param",
            "master",
            "1",
            "lim_ceiling_db",
            "--",
            "-1",
        ])
        .expect("set");
        let shown = run_with(&["show"]).expect("show");
        let shown: serde_json::Value = serde_json::from_str(&shown).expect("json");
        let limiter = &shown["master"]["devices"][0];
        assert_eq!(limiter["kind"], "limiter");
        assert_eq!(limiter["lim_ceiling_db"], -1.0);
        let error = run_with(&["device-remove", "master", "2"]).expect_err("only one");
        assert!(error.to_string().contains("master"), "{error}");
        std::fs::remove_file(&path).expect("clean up");
        let help = |name: &str| {
            let mut cli = Cli::command();
            let found = cli.find_subcommand_mut(name).expect("command");
            found.render_long_help().to_string()
        };
        assert!(help("device-insert").contains("master"));
        assert!(help("master-set-volume").contains("device-insert master"));
        assert!(help("metronome-set-enabled").contains("リミッター"));
    }

    #[test]
    fn show_exposes_ids_and_the_revision_and_commands_can_use_them() {
        let path = std::env::temp_dir().join(format!("aoto-ids-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let run_with = |revision: Option<&str>, args: &[&str]| {
            run(&Cli {
                project: path.clone(),
                live: false,
                expected_revision: revision.map(|r| r.parse().expect("revision")),
                expected_document: None,
                gesture: None,
                action: parse(args),
            })
        };
        let shown =
            |text: String| -> serde_json::Value { serde_json::from_str(&text).expect("json") };
        run_with(None, &["track-add", "Kick"]).expect("add");
        run_with(None, &["track-add", "Bass"]).expect("add");
        let before = shown(run_with(None, &["show"]).expect("show"));
        assert_eq!(before["revision"], 2);
        let bass = before["tracks"][1]["id"].as_u64().expect("id");

        // 番号 1 を消すと Bass は番号 1 になるが、id はそのまま。
        run_with(Some("2"), &["track-remove", "1"]).expect("remove");
        let renamed =
            run_with(None, &["track-rename", &format!("id:{bass}"), "Sub"]).expect("rename");
        let after = shown(renamed);
        assert_eq!(after["revision"], 4);
        assert_eq!(after["tracks"][0]["name"], "Sub");
        assert_eq!(after["tracks"][0]["id"], bass);

        // 古い revision を前提にしたコマンドは、ファイルを書き換えない。
        let text = std::fs::read_to_string(&path).expect("read");
        let error = run_with(Some("2"), &["track-remove", "1"])
            .expect_err("stale")
            .to_string();
        assert!(
            error.contains("revision 4") && error.contains("expected revision 2"),
            "{error}"
        );
        let error = run_with(Some("4"), &["show"])
            .expect_err("show")
            .to_string();
        assert!(error.contains("--expected-revision"), "{error}");
        let unchanged = std::fs::read_to_string(&path).expect("read");
        let _ = std::fs::remove_file(&path);
        assert_eq!(unchanged, text);
    }

    #[test]
    fn commands_persist_between_invocations() {
        let path = std::env::temp_dir().join(format!("aoto-test-{}.aoto", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cli = |args: &[&str]| Cli {
            project: path.clone(),
            live: false,
            expected_revision: None,
            expected_document: None,
            gesture: None,
            action: parse(args),
        };
        run(&cli(&["track-add", "Bass"])).expect("add");
        run(&cli(&["tempo-set", "174"])).expect("tempo");
        assert!(run(&cli(&["clip-set", "1", "1", "Riff"])).is_err());
        run(&cli(&["undo"])).expect("undo");
        let shown = run(&cli(&["show"])).expect("show");
        let _ = std::fs::remove_file(&path);
        assert!(
            shown.contains("\"Bass\"") && shown.contains("120.0"),
            "{shown}"
        );
    }

    /// 音の終わりが切れるクリップは、コマンドの結果と `show` に出る。鳴りきるようにすれば、出ない。
    #[test]
    fn the_answer_names_the_clips_whose_sound_is_cut() {
        let directory = std::env::temp_dir().join(format!("aoto-cli-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("directory");
        let project = directory.join("song.aoto");
        let aoto = |args: &[&str]| {
            let named = ["aoto", "--project", project.to_str().expect("path")];
            let cli = Cli::try_parse_from(named.into_iter().chain(args.iter().copied()));
            let answer = run(&cli.expect("parse")).expect("ok");
            serde_json::from_str::<serde_json::Value>(&answer).expect("json")["cut_clips"].clone()
        };
        let content = aoto_core::Identity::from_digest(1 << 20, [1; 32]).token();
        aoto(&["asset-add", "a.wav", &content, "1", "48000", "24240"]);
        aoto(&["audio-track-add", "L"]);
        aoto(&["scene-add", "A"]);
        // 1.01 拍: 1 拍に切り捨てる。
        let cut = aoto(&["clip-set-audio", "1", "1", "1"]);
        assert_eq!(cut[0]["length_beats"], 1.0);
        assert_eq!(cut[0]["sound_beats"], 1.01);
        assert_eq!(aoto(&["show"]), cut);
        assert!(aoto(&["clip-set-length", "1", "1", "2"]).is_null());
        assert!(
            aoto(&["tempo-set", "240"]).is_array(),
            "速くすれば、また切れる"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }
}
