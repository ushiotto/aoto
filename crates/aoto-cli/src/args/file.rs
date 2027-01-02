//! 文書と、音声ファイル。

use crate::args::values::{pad_target, slice_by};
use aoto_core::{AssetRef, ClipRef, HostRef, PadRef, SceneRef, TrackRef};
use aoto_ipc::{
    DocumentId, Expected, FileIdentity, ImportTarget, JobId, OutlinePart, Request, SeveralOrder,
    SoundSeen, Spread,
};
use clap::Subcommand;
use std::path::PathBuf;

/// 文書と音声ファイル、その中身を読むこと、それが仕事になったもの。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum FileAction {
    /// (--live のみ) 起動中のアプリを空のプロジェクトにする。保存していない変更は捨てる
    New,
    /// (--live のみ) 起動中のアプリでプロジェクトファイルを開く。保存していない変更は捨てる
    Open {
        /// 開く .aoto
        path: PathBuf,
    },
    /// (--live のみ) 起動中のアプリのプロジェクトを保存する。開いたあとでファイルが変わっていたら
    /// (ほかの aoto が保存した)、別の場所への保存ならそこにもうファイルがあったら、何も書かずに断る (終了コード 5)。
    /// 書き始めてから断られたら、触っているつまみと続いているジェスチャーは、そこで終わる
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
        /// その作業のあとでファイルが変わっていても、ファイルを見られなくても取り戻す。ファイルは見ない: ドライブがなくても、答えなくても取り戻せる。
        /// 付けなければ、変わっていれば終了コード 5、見られなければ終了コード 1 で断る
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
    /// --track・--new-track・--sampler・--table・--drums を付けると、取り込んだ音をそこに入れる。Undo 1 回で、参照も、入れたものも戻る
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
        /// このトラック (番号か id:<n>) の、ウェーブテーブルの表にする。トラックの音源はウェーブテーブルに替わる (Undo で戻る)。長さは、
        /// 2,048 フレームの倍数 (256 周期まで) か、全体で 1 周期 (16 から 2,047 フレーム)。ほかは断り、何も取り込まない
        #[arg(long, value_name = "TRACK", conflicts_with_all = ["place", "scene", "sampler"])]
        table: Option<TrackRef>,
        /// このトラック (番号か id:<n>) のドラムのパッドの音にする。どのパッドかは、--pad か --note
        #[arg(long, value_name = "TRACK", requires = "hit", conflicts_with_all = ["place", "scene", "sampler", "table"])]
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
    /// 頭のほうから 4096 個まで)、`onsets_left_out` に、入りきらなかった数。--start と --end で、範囲を決めて細かく見られる (打音も、その範囲のもの)。
    /// `hit_before` と `last_hit` は、範囲の頭と終わりの、それぞれすぐ手前の打音。読み込めていない音 (show の "samples" が ready でない)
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
    /// (--live のみ) ウェーブテーブルの表にしている音声ファイルの、並んだ波形の絵を JSON で表示する。`table_outline` の "waves" に、1 周期
    /// ずつ: 128 等分した幅ごとの、いちばん低いところと高いところが 1 文字ずつ (0-9A-Za-z の順に高く、0 が -1.8、z が 1.8)。読み込めていない
    /// 表 (show の "samples" で、form が table のものが ready でない) なら断る。何も変えない
    TableOutline {
        /// アセットの番号 (1 始まり、show の "assets" の順) か id:<n>
        asset: AssetRef,
    },
    /// (--live のみ) オーディオクリップの鳴らす区間を聞いて、テンポと 1 拍めを推定し、"`clip_tempo`" に出す。言うだけで、何も変えない。中身は
    /// sound-tempo と同じ ("estimate"、"`named_bpm`"、"`beside_name`")。"`first_frame`" は、ファイルの頭から数えたフレーム。
    /// 使うなら、"offers" のどれか 1 つを、batch で 1 つの編集にする: clip-set-warp-tempo <TRACK> <SCENE> <bpm> と、"`first_frame`" があれば
    /// clip-set-start <TRACK> <SCENE> <`first_frame`>、"`length_beats`" があれば clip-set-length <TRACK> <SCENE> <`length_beats`>。
    /// 人が変えた長さとループを動かす使い方は、出ない。マーカーが 3 つ以上あるクリップには、どれも出ない。
    /// 上限に入らず、少しずつ読む音 (show の "samples" が streamed) なら、ファイルを読む仕事になり、終わるまで待つ (やめるのは job-cancel)。
    /// そのときは "streamed" が付き、"offers" は出ない: ワープには、音のまるごとがメモリに要る。聞くのは区間の頭から 4 時間までで、途中までなら
    /// "`heard_until`" に、聞いたところの終わりのフレームが出る。どちらでもない音なら断る
    ClipTempo {
        /// トラックの番号 (1 始まり) か id:<n>
        track: TrackRef,
        /// シーンの番号 (1 始まり) か id:<n>、または clip:<n>
        scene: ClipRef,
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

impl FileAction {
    pub(crate) fn request(&self, expected: Expected) -> Request {
        match self {
            Self::AssetImport {
                path,
                track,
                scene,
                new_track,
                sampler,
                table,
                drums,
                pad,
                note,
                seen,
            } => Request::AssetImport {
                path: path.clone(),
                into: match (*sampler, *track, *scene) {
                    _ if drums.is_some() => pad_target(*drums, *pad, *note),
                    _ if table.is_some() => table.map(|track| ImportTarget::Table { track }),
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
            Self::TableOutline { asset } => Request::TableOutline { asset: *asset },
            Self::ClipTempo { track, scene } => Request::ClipTempo {
                track: *track,
                scene: *scene,
            },
            Self::ClipDetail { track, scene } => Request::ClipDetail {
                track: *track,
                scene: *scene,
            },
            Self::LineDetail { track, target } => Request::LineDetail {
                track: *track,
                target: (*target).into(),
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
