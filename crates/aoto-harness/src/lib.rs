//! リポジトリ全体の決まりを検査するテストと、性能の計測の置き場。製品には入らない。
//!
//! - `tests/layering.rs` — クレートの層 (どのクレートが何に依存してよいか)
//! - `tests/golden_audio.rs` — 音の回帰 (決まったプロジェクトを書き出し、コミット済みの指紋と比べる)
//! - `tests/commands_to_file.rs` — コマンドで作った状態が、ファイルの検査を通り、鳴らせること
//! - [`mod@bench`] と `src/bin/aoto-bench.rs` — エンジンの性能の計測 (`scripts/bench.sh`)
//! - [`versus`] — 2 つの版の計測のプログラムを、周期の数で比べた判定 (`scripts/bench-compare.sh`)
//! - [`projects`] — 指紋と計測が使う、決まったプロジェクト
//! - [`sounds`] — そのプロジェクトが鳴らす、計算で作ったサンプル

pub mod bench;
pub mod projects;
pub mod sounds;
pub mod streamed;
pub mod versus;
