//! `aoto` CLI。サブコマンドは `aoto_core::Command` そのもの (flatten) なので、
//! コアにコマンドを足せば CLI にも必ず現れる。出力は常に JSON。
//!
//! 状態を読む・変える操作は、どれも 1 つの依頼 ([`aoto_ipc::Request`]) にして `aoto-app` に渡す:
//! ファイルモードは `aoto_app::execute_on_file`、`--live` は起動中のアプリ (その中の `aoto_app::App::execute`)。
//!
//! サブコマンドを足すところは [`args`]: 型と、それが表す依頼が、主題ごとのファイルに並んでいる。

mod args;
mod error;
mod live;
mod report;
mod run;

#[cfg(test)]
mod command_tables;
#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;

use crate::args::help::command;
use crate::args::Action;
use crate::report::{emit, explained, failure_report};
use crate::run::run;
use aoto_core::Revision;
use aoto_ipc::DocumentId;
use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;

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
        --live の結果の \"driven\" は、鳴っているクリップのエンベロープか曲の線が動かしている値 (マクロなら、位置)。\"heard\" が、いま鳴っている\n\
        値で、画面のつまみが見せるもの。\"stored\" は、つまみにしまってある値: 線が終わると、これに戻る。\n\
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
    /// (つまみを少しずつ動かすなど。batch なら、同じデバイスの同じパラメータの組) は、Undo 1 回でまとめて戻る。ジェスチャーは、ほかの編集か Undo / Redo か、アプリの保存 (--live save。書き始めてから断られたものも) で終わる
    #[arg(long, global = true, value_name = "KEY")]
    gesture: Option<String>,
    #[command(subcommand)]
    action: Action,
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
