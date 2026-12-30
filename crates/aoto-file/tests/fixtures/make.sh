#!/bin/sh
# いまの aoto で、この版の見本 (v<版>-<名前>.aoto) を作る。
#
#   AOTO=target/debug/aoto sh crates/aoto-file/tests/fixtures/make.sh <版> <名前>...
#
# 名前は、同じフォルダのスクリプトの名前 (`history` など)。1 つも書かなければ、全部。置き場所は TO で変えられる (省くと、このフォルダ)。
# 作業は一時フォルダでして、できたファイルだけを写す (排他のファイルや、書きかけを残さない)。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
version=$1
shift
to=${TO:-$here}
AOTO=$(cd "$(dirname "$AOTO")" && pwd)/$(basename "$AOTO")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [ $# -eq 0 ]; then
  for script in "$here"/*.sh; do
    name=$(basename "$script" .sh)
    case "$name" in make | verdicts) continue ;; esac
    set -- "$@" "$name"
  done
fi
for name in "$@"; do
  AOTO=$AOTO OUT="$work/v$version-$name.aoto" sh "$here/$name.sh"
done
cp "$work"/v"$version"-*.aoto "$to"/
