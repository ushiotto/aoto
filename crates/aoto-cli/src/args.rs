//! サブコマンドと、それが表す依頼 ([`request`])。clap が読む型は、主題ごとのファイルにある。

pub(crate) mod audio;
pub(crate) mod file;
pub(crate) mod help;
pub(crate) mod keys;
pub(crate) mod preset;
pub(crate) mod render;
pub(crate) mod sound;
pub(crate) mod table;
pub(crate) mod take;
pub(crate) mod values;

use crate::args::audio::AudioAction;
use crate::args::file::FileAction;
use crate::args::render::RenderArgs;
use crate::args::table::TableAction;
use crate::args::values::{batch_commands, slice_by};
use crate::error::CliError;
use crate::Cli;
use aoto_core::{ClipRef, Command, SceneRef, SongPosition, TrackRef};
use aoto_ipc::{
    BounceOrder, BounceWhat, Expected, HandGrip, MidiExportOrder, MidiOrder, MidiWhat, Request,
    SliceOrder,
};
use clap::Subcommand;
use std::path::PathBuf;

/// サブコマンドのすべて。clap は enum 1 つを 1 つの関数で組み立て、最適化しないビルドでは、その枠が variant と引数の数だけ大きくなるので、
/// 組に分けてある (`the_whole_cli_is_built_and_read_in_a_small_stack`)。並びは `--help` の並び。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum Action {
    /// 現在のプロジェクトを JSON で表示する (状態は変えない)
    Show,
    /// クリップか曲を、頭 (拍 0) から WAV (ステレオ) に書き出し、音量の要約を JSON で返す。
    /// 起動中のアプリの再生位置 (頭出し・停止) は、書き出しに影響しない。
    /// 何を鳴らすかは --scene / --clip か --song で指す (プロジェクトファイルは、何が鳴っているかを持たない)。
    /// --live で --scene も --clip も付けなければ、起動中のアプリで起動してあるクリップを書き出す。アプリで曲を鳴らしているトラックは
    /// 無音になる (曲を書き出すのは --song)。
    /// JSON の `lufs` (聞こえる大きさ)・`loudness_range` (その幅、LU)・`true_peak_db` (サンプルのあいだまで見たピーク、dBTP) は、ファイルに入れた
    /// 全部 (頭の無音も余韻も) の、丸める前の値。短すぎるか無音なら null
    Render(RenderArgs),
    /// トラックの音を書き出して、新しいオーディオトラック (いちばん後ろ) にする。何で鳴らすかは、--song (曲) か、SCENE (スロットのクリップ)
    ///
    /// 書くのは、デバイスチェーンを出た音 (ストリップの前、32 bit 浮動小数。0 dB を超えたところも残る)。ほかのトラックを鍵にしたコンプレッサーも効いている。
    /// 新しいトラックは、音量・パン・行き先・センドと、それを動かす線と LFO を受け継ぐので、あとから直せる。もとのトラックはオフにして残し
    /// (track-set-off。計算もしない)、MIDI の割り当ても、もとに残る。Undo 1 回で全部戻る (書いたファイルは残る)。
    /// もとがほかのトラックのコンプレッサーの鍵なら、オフではなくミュートにする: 鍵としては効き続け、CPU も使い続ける (前からのセンドは、あとからに替える。
    /// ミュートしても鳴るため)。どちらにしたかは、結果の `kept` ("off"・"muted")。
    /// すき間のあとの配置の頭で値が飛ぶ線は、その点が多くて 7 ミリ秒手前 (無音の中) に写る。音の頭が、もとと同じ値で鳴るため。
    /// クリップは、いまのテンポのワープ (曲の途中で変わるなら、変化ごとのマーカー): テンポを変えなければ、書いた音がそのまま鳴り、変えればついていく。
    /// ワープを入れられなければ、結果の `follows_tempo` が false: 途中でテンポの変わる曲で、音がメモリに入らないほど長いか、となりとの比が大きすぎるとき。
    /// フォローアクションは、頭から鳴らし直すか止めるものだけを移す。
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
        /// もとのトラックを、同じ段で消す (Undo で戻る)。ほかのトラックの鍵になっていれば断る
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
    /// クリップとノートの長さは、曲の頭のテンポで決める (途中のテンポの変化は見ない)。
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
    /// テンポと拍子は見せるだけで、プロジェクトのものは変えない。途中でテンポが変わるなら、"changes" が、曲に置く (midi-import の
    /// --tempos-at) と、そこでのテンポがいくつになり ("first"。ファイルに書いていなければ 120)、いくつ置けるかを言う
    MidiRead {
        /// 読む .mid (16 MiB まで)
        path: PathBuf,
    },
    /// MIDI ファイル (.mid) のトラック 1 つを、空のスロットに、ノートのクリップとして置く (Undo 1 回で戻る)
    ///
    /// 位置と長さは、格子に寄せず、そのまま。クリップの長さは、小節に切り上げる (1024 拍まで。そこから先で始まるノートは落とす)。
    /// ノートが 4096 を超えるなら、断る。入れるのはノートだけで、拍子・コントローラー・ピッチベンドは入らない。テンポの変化は、--tempos-at を付けたときだけ。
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
        /// ファイルの途中のテンポの変化も、曲に置く。ファイルの頭を、曲のこの位置に合わせる (0 か 1:1 が曲の頭)
        ///
        /// この位置からファイルの終わりまでにある曲の変化は、置き換わる (この位置ちょうどのものも。終わりちょうどのものは残る)。1/16 拍より
        /// 近い変化は、時間が変わらないように、まとめる。置く前の数と、そこでのテンポは、midi-read の "changes"。クリップは曲に並ばない
        #[arg(long, value_name = "POSITION")]
        tempos_at: Option<SongPosition>,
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
    Table(TableAction),
    #[command(flatten)]
    Audio(AudioAction),
    #[command(flatten)]
    Command(Command),
}

/// 操作を、`aoto-app` に渡す依頼にする。`show` と `render` は、どちらも見せてもらうだけ。
/// `input` は、`batch` がコマンドを読む標準入力。
pub(crate) fn request(cli: &Cli, input: impl std::io::Read) -> Result<Request, CliError> {
    let expected = Expected {
        document: cli.expected_document,
        revision: cli.expected_revision,
    };
    let edits = matches!(
        cli.action,
        Action::Command(_) | Action::Batch { .. } | Action::Touch { .. }
    );
    if cli.gesture.is_some() && !edits {
        return Err(CliError::NothingToGesture);
    }
    let gesture = cli.gesture.clone();
    let request = match &cli.action {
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
            tempos_at,
        } => Request::MidiImport {
            order: MidiOrder {
                path: path.clone(),
                from: *from,
                channel: *channel,
                track: *track,
                scene: *scene,
                tempos_at: *tempos_at,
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
        Action::Render(render) => render.request(cli.live)?,
        Action::File(action) => action.request(expected),
        Action::Table(action) => action.request(expected),
        Action::Audio(action) => action.request(expected)?,
    };
    if expected != Expected::NOTHING && request.expected().is_none() {
        return Err(CliError::NothingToExpect);
    }
    Ok(request)
}
