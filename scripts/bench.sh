#!/bin/sh
# エンジンの性能を測る。決まったプロジェクト (音の指紋と同じもの、上限のトラック数のもの) を
# release ビルドでオフラインに書き出し、結果を JSON で標準出力に、基準値との比較を標準エラーに出す。
#
#   scripts/bench.sh            測って、docs/perf-baseline.md と比べる (落ちていたら warning。終了コードは 0)
#   scripts/bench.sh --update   測って、docs/perf-baseline.md を書き直す (意図して性能が変わったとき)
#   scripts/bench.sh --smoke    短く測り、動くことだけを確かめる (scripts/check.sh bench、CI)
#
# 数値の意味と、後退とみなす境は docs/perf-baseline.md。計測の中身は crates/aoto-harness/src/bench.rs。
# ほかの重い処理を止めてから実行する (ビルド中やテスト中に測ると遅く出る)。
set -eu
cd "$(dirname "$0")/.."

commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain)" ] || commit="$commit-dirty"
cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m)
os="$(uname -s) $(uname -r) $(uname -m)"
# 測り始めるときの load average (1 分)。高ければ、基準値の表に「暫定」と書かれる。
load=$(uptime | sed -E 's/.*load averages?: *([0-9.]+).*/\1/')

exec cargo run --quiet --release --locked -p aoto-harness --bin aoto-bench -- \
  --baseline docs/perf-baseline.md \
  --commit "$commit" --cpu "$cpu" --os "$os" --date "$(date +%F)" --load "$load" "$@"
