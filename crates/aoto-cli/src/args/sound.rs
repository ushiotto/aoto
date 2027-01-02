//! 音のフォルダ。

use crate::args::values::seconds;
use crate::error::CliError;
use crate::run::absolute;
use aoto_ipc::{Expected, PreviewChange, Request, SoundCursor, SoundQuery, SoundSeen};
use clap::Subcommand;
use std::path::PathBuf;

#[cfg(doc)]
use crate::args::take::TakeAction;

/// 音のフォルダ。別の型なのは、[`TakeAction`] と同じ理由。
#[derive(Debug, PartialEq, Subcommand)]
pub(crate) enum SoundAction {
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
    /// asset-import に渡す。"`named_bpm`" は、名前に書いてあるテンポ (bpm が隣にある数だけ)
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
    /// 見つけた音のテンポと 1 拍めを推定して、"sounds" の "tempo" に出す。言うだけで、何も変えない。"estimate" の "state" が known なら
    /// "bpm"・"half"・"double" (半分か倍と取り違えやすい)、小節の頭とみなした拍 "`first_frame`" (場所が分からなければ出ない)、終わりまで同じ
    /// テンポか "steady"。unknown なら "why" に理由。ファイルの名前に「174bpm」のように書いてあれば "`named_bpm`" に出し、推定がそれと
    /// 同じか・半分か・倍か・違うかを "`beside_name`" に出す。読み方・控え・--live での代わり方は sound-outline と同じ
    /// (波形の絵の頼みとも、互いに代わる)
    #[command(name = "sound-tempo")]
    Tempo {
        /// 音 (sound-search の "path")
        path: PathBuf,
        /// その音のしるし (sound-search の "seen")。いまのファイルが違えば、断る
        #[arg(long, value_name = "SEEN")]
        seen: SoundSeen,
    },
    /// (--live のみ) 取り込んでいない音を鳴らす (試し聞き)。**起動中のアプリが、スピーカーから音を出す**。聞かずに確かめるなら sound-outline。
    /// 答えは待たせずに返る ("audible":true と、大きさ "status" の "preview" の "settings")。どうなったかは audio-status の "preview" の
    /// "sound" ("state" が reading・waiting・playing・ended・`too_loud`・failed、ピーク "`peak_db`"、0 dBFS を超えた値の数 "`samples_over_0db`"、途切れた回数 "gaps")。プロジェクトは変わらず、
    /// 書き出しにも録音にも入らない。sound-play-set --follow-tempo=true で、曲が動いていれば、曲の次の境界から鳴る: 待っているあいだの "state" は waiting で、
    /// "at" が場所 (小節・拍・tick)。待っているあいだに曲が止まれば、鳴らずに終わる。前の音は止まり、鳴るのは最後に頼んだものだけ。sound-stop・transport-stop・録音の開始・別の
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
        /// 曲のテンポに合わせて伸び縮みさせる (true)・もとの速さで鳴らす (false。はじめはこちら)。高さは変わらない。次に鳴らす音から効く。
        /// 音のテンポは、名前に書いてあるものが先で、なければ推定。分からない音と長い音は、もとの速さで鳴らし、わけが状態の `tempo` に出る。
        /// 曲が動いていれば、起動と同じ境界 (launch-set-quantize) から鳴る。もとの速さの音は、次の拍から。境界が none なら、すぐ。
        /// 境界に来るのは、推定した 1 拍め (それより前の音は、境界の前に鳴る)。はっきりしなければ、ファイルの頭。待つあいだに曲のテンポが変われば、作り直す
        #[arg(long, value_name = "BOOL")]
        follow_tempo: Option<bool>,
    },
}

impl SoundAction {
    pub(crate) fn request(&self, expected: Expected) -> Result<Request, CliError> {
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
            Self::Tempo { path, seen } => Request::SoundTempo {
                path: absolute(path)?,
                seen: seen.clone(),
            },
            Self::Play { path, seen, over } => Request::SoundPlay {
                path: absolute(path)?,
                seen: seen.clone(),
                over: *over,
            },
            Self::Stop => Request::SoundStop,
            Self::PlaySet {
                level,
                on_choosing,
                follow_tempo,
            } => Request::SoundPlaySet {
                change: PreviewChange {
                    level_db: *level,
                    on_choosing: *on_choosing,
                    follow_tempo: *follow_tempo,
                },
            },
        })
    }
}
