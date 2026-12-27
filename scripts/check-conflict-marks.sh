#!/bin/sh
# マージの衝突の印 (<<<<<<<、|||||||、>>>>>>>) が残ったファイルがあれば、場所を言って落ちる。
# 文書に残った印は、コンパイルでもテストでも見つからない。真ん中の ======= は、Markdown の見出しにもなるので見ない。
#
#   scripts/check-conflict-marks.sh            作業ツリー (git が追っているファイル)
#   scripts/check-conflict-marks.sh --cached   コミットするもの
set -eu
cd "$(git rev-parse --show-toplevel)"

status=0
marks=$(git grep "$@" -nIE '^(<{7}|\|{7}|>{7})( |$)') || status=$?
case "$status" in
  0)
    printf '%s\n' "$marks" >&2
    echo "error: マージの衝突の印が残っています。両側を読んで 1 つにまとめ、印の行を消してください。" >&2
    exit 1
    ;;
  1) ;;
  *) exit "$status" ;;
esac
