//! 書き出し (`render`)。

use crate::args::values::{export_clips, Encoding, TailLength};
use crate::error::CliError;
use aoto_core::{SceneRef, SongPosition};
use aoto_ipc::{ExportFormat, ExportOrder, ExportWhat, Request};
use std::path::PathBuf;

#[derive(Debug, PartialEq, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "どれも、付けるか付けないかの、独立したオプション"
)]
pub(crate) struct RenderArgs {
    /// 出力先の .wav
    pub(crate) out: PathBuf,
    /// このシーンの行を鳴らす (scene-launch と同じ。その行にクリップがないトラックは鳴らない)
    #[arg(long, value_name = "SCENE")]
    pub(crate) scene: Option<SceneRef>,
    /// このクリップを鳴らす (clip-launch と同じ)。何度でも書ける。--scene のあとに適用する
    #[arg(long, num_args = 2, value_names = ["TRACK", "SCENE"], action = clap::ArgAction::Append)]
    pub(crate) clip: Vec<String>,
    /// 曲 (すべてのトラックの、arrange-add で置いた配置) を、頭から最後の配置の終わりまで鳴らす。
    /// スロットのクリップと、トランスポートのループは入らない
    #[arg(long, conflicts_with_all = ["scene", "clip", "bars", "seed"])]
    pub(crate) song: bool,
    /// (--song のみ) 書き出し始める位置 (拍か、小節:拍)。頭から鳴らして切り出すので、全部を書き出して切ったものと同じ音になる
    // `requires` だけでは足りない: clap は、`--song` と両立しないものがあると、`--song` がなくても通す。
    #[arg(long, value_name = "POSITION", requires = "song",
          conflicts_with_all = ["scene", "clip", "bars", "seed"])]
    pub(crate) from: Option<SongPosition>,
    /// (--song のみ) 書き出し終える位置 (拍か、小節:拍)。そこで始まるものは入らない。省くと、最後の配置の終わり
    #[arg(long, value_name = "POSITION", requires = "song",
          conflicts_with_all = ["scene", "clip", "bars", "seed"])]
    pub(crate) to: Option<SongPosition>,
    /// 終わりのあとに、余韻のために足す秒数か、silent (余韻が鳴り終わるまで)。
    /// 足すときは、終わりですべてのトラックを止める (track-stop-now と同じ): 折り返した次の回も、--to のあとの配置も鳴らない。
    /// 曲か、余韻を足した書き出しが、音の途中で切れたら、JSON の `cut_off_db` に、終わりの 10 ミリ秒のピーク (dBFS) が出る
    /// (-60 dBFS を超えるときだけ)
    #[arg(long, value_name = "SECONDS|silent", default_value = "0")]
    pub(crate) tail: TailLength,
    /// (--tail silent のみ) 鳴りやまないとき (フィードバック 100 % 以上のディレイなど) に切る、終わりからの秒数。省くと 60
    #[arg(long, value_name = "SECONDS")]
    pub(crate) tail_limit: Option<f64>,
    /// 書き出す長さ (プロジェクトの拍子の小節数)。ループが入っていれば、そのあいだ折り返し続ける。
    /// この長さちょうどで、1 拍めから始まる: 遅れるデバイスがあっても頭に無音は入らず、終わりも欠けない。
    /// 終わりで鳴っている音や、フィルターなどの余韻のために長くするには、--tail を付ける
    #[arg(long, default_value_t = 4.0)]
    pub(crate) bars: f64,
    /// メトロノームを入れる (入れなければ、プロジェクトで入れてあっても書き出さない。カウントインは書き出さない)。
    /// クリックは、マスターのデバイスのあとで足す: 最後にリミッターを挿していても、そのぶんだけ天井を超えうる
    #[arg(long)]
    pub(crate) click: bool,
    /// フォローアクションの選び方の種。同じ種なら、いつも同じ演奏になる。省くと 0 (起動中のアプリでいま鳴っているものを
    /// 書き出すときは、アプリの種)
    #[arg(long)]
    pub(crate) seed: Option<u32>,
    #[arg(long, default_value_t = 48_000)]
    pub(crate) sample_rate: u32,
    /// PCM (i24/i16) は範囲外をクリップする。統計は変換前の値
    #[arg(long, value_enum, default_value = "f32")]
    pub(crate) format: Encoding,
    /// トラック・リターン・グループを、1 本ずつのファイルにもする。OUT は新しく作るフォルダになり (何かあれば断る)、`00 Master.wav` (ミックス) と、
    /// `01 <名前>.wav` からの番号つきのファイルが入る。どれも同じ長さで、頭がそろっている。取り出すのはトラックの音量・パン・ミュート・ソロの
    /// あとなので、ミュートかオフか、ほかのソロで聞こえないトラックは、無音のファイルになる (JSON の `silenced`)。
    /// JSON の `group` のないステムを足すと、マスターに入る音になる (f32 のときだけ。足す順による丸めの差は残りうる。i24/i16 では、丸めと、0 dB を超えた
    /// ぶんの差も出る)。`mastered` が true なら、マスターの音量かデバイスか、曲の時間の線か、LFO のぶん、ミックスとは違う (ステムは、マスターの前の音)。クリック (--click) が入るのは、ミックスだけ
    #[arg(long)]
    pub(crate) stems: bool,
    /// ミックスのピークを、この大きさ (-60〜0 dBFS) にする: 全体に、同じゲインを 1 つ掛ける (上げも下げもし、形は変えない)。
    /// 2 度鳴らして、1 度めに測る。見るのはサンプルの値で、サンプルのあいだのピーク (JSON の `true_peak_db`) は、これを超えうる。
    /// JSON の `gain_db` が、掛けたゲイン。大きさの値 (`peak_db`・`lufs`・`cut_off_db` など) は、どれも掛けたあとの値。無音なら、何も変えない。
    /// --stems なら、どのファイルにも、ミックスから決めた同じゲインを掛ける。ステムだけが 0 dB を超えることがあり、i24/i16 では切れるので、f32 を勧める
    #[arg(long, value_name = "DB", allow_negative_numbers = true)]
    pub(crate) normalize: Option<f64>,
    /// ミックスの聞こえる大きさを、この大きさ (-60〜0 LUFS) にする。ひずませたり抑えたりはしない: ゲインだけなので、ピークは 0 dB を超えうる
    /// (`samples_over_0db` と `true_peak_db`)。超えたくなければ、--true-peak か --normalize も付ける。そのときは、どれも超えない、
    /// いちばん大きいゲインになり、LUFS に届かなければ、JSON の `short_lu` に、足りないぶんが出る。短すぎるか無音なら、変えない
    #[arg(long, value_name = "LUFS", allow_negative_numbers = true)]
    pub(crate) lufs: Option<f64>,
    /// ミックスの True Peak を、この大きさ (-60〜0 dBTP) にする。見積もりなので、荒く詰まった音では、1 dB の余りを見ておく
    #[arg(long, value_name = "DBTP", allow_negative_numbers = true)]
    pub(crate) true_peak: Option<f64>,
    /// (--format i24 か i16 のみ) 丸めの前に、最下位ビットの大きさの雑音 (TPDF ディザー) を足す。小さい音のひずみが、一様な雑音になる。
    /// 同じ注文なら、いつも同じファイルになる。ミュートかソロで無音のステムには足さない
    #[arg(long)]
    pub(crate) dither: bool,
}

impl RenderArgs {
    /// `live` は、起動中のアプリに頼むか (いま鳴っているものを書き出せる)。
    pub(crate) fn request(&self, live: bool) -> Result<Request, CliError> {
        let Self {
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
        } = self;
        let clips = export_clips(clip)?;
        let what = match (song, scene, clips.is_empty()) {
            (true, ..) => ExportWhat::Song {
                from: *from,
                to: *to,
            },
            // 起動中のアプリで、いま鳴っているもの。
            (_, None, true) if live => ExportWhat::Playing { bars: *bars },
            (_, None, true) => return Err(CliError::NothingToPlay),
            (_, scene, _) => ExportWhat::Launched {
                scene: *scene,
                clips,
                bars: *bars,
            },
        };
        Ok(Request::Export {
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
        })
    }
}
