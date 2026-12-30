#!/bin/sh
# エンジンが前より遅くなっていないかを、2 つの版の計測のプログラムを交互に動かして、CPU の周期の数で比べる (1 分ほど。ほかのビルドで混んでいると、確かめ直すので 2〜3 分)。
# 時間と違って、ほかの重い処理が少し動いていてもよい。前のプログラムを自分自身とも比べ、2 % を超えて離れたら判定しない。
# 3 % 以上増えていたら「遅くなった」と言って、終了コード 1。
#
#   scripts/bench-compare.sh                     作り直し (#392) の始まりの版と比べる (このスクリプトが main に入った commit)
#   scripts/bench-compare.sh <commit> [名前...]  その commit と、名前のプロジェクトだけを比べる (名前は scripts/bench.sh の出力)
#
# 前の版は、その commit から作って target/compare/ に置く (初回だけ数分)。この比べ方を知らない、これより古い版とは比べられない。
# 出てくる表を、PR の「検証」に貼る。締め切りに間に合うかは、ここからは言えない (scripts/bench.sh)。
set -eu
cd "$(dirname "$0")/.."

start=$(git log --diff-filter=A --format=%H origin/main -- scripts/bench-compare.sh | tail -n 1)
want=${1:-$start}
[ -n "$want" ] || { echo "error: 始まりの版がまだ main にありません。比べる commit を渡してください" >&2; exit 1; }
[ $# -eq 0 ] || shift
commit=$(git rev-parse --verify --quiet "$want^{commit}") || { echo "error: 知らない commit です: $want" >&2; exit 1; }

git cat-file -e "$commit:scripts/bench-compare.sh" 2>/dev/null || {
  echo "error: $want は、この比べ方を知らない古い版です。$(basename "$0") が入ったあとの commit を渡してください" >&2
  exit 1
}

home=target/compare
old=$home/$commit
if [ ! -x "$old" ]; then
  echo "前の版を作っています: $(git log -1 --format='%h %s' "$commit")" >&2
  rm -rf "$home/source"
  mkdir -p "$home/source"
  # 日付は、いまにする (-m): commit の日付のままだと、cargo が、前に作った別の版の部品を新しいと思って使い回す。
  git archive "$commit" | tar -x -m -C "$home/source"
  root=$PWD
  (cd "$home/source" && CARGO_TARGET_DIR="$root/$home/target" cargo build --quiet --release --locked -p aoto-harness --bin aoto-bench)
  cp "$home/target/release/aoto-bench" "$old"
fi

cargo build --quiet --release --locked -p aoto-harness --bin aoto-bench
for name in "$@"; do set -- "$@" --only "$name"; shift; done
echo "前: $(git log -1 --format='%h %s' "$commit")" >&2
exec "${CARGO_TARGET_DIR:-target}/release/aoto-bench" --against "$old" "$@"
