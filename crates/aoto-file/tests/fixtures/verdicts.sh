#!/bin/sh
# 版 4 を最後に読み書きした aoto (10aa0b8) が、tests/differential.rs の場合を開けたかどうかを書き出す。
# 手順は tests/differential.rs の先頭。
#
#   AOTO=<版 4 の aoto> CASES=<場合を書き出したフォルダ> sh crates/aoto-file/tests/fixtures/verdicts.sh
set -eu
out="$(dirname "$0")/v4-verdicts.tsv"
: > "$out.tmp"
for file in "$CASES"/*.aoto; do
  name=$(basename "$file" .aoto)
  if "$AOTO" --project "$file" show > /dev/null 2>&1; then
    verdict=accepted
  else
    code=$?
    # 断るのは、終了コード 1 か 2。それ以外 (panic の 101 など) は、答えにしない。
    [ "$code" -le 2 ] || { echo "error: $name: exit code $code" >&2; exit 1; }
    verdict=refused
  fi
  printf '%s\t%s\n' "$name" "$verdict" >> "$out.tmp"
done
LC_ALL=C sort "$out.tmp" > "$out"
rm "$out.tmp"
wc -l < "$out"
