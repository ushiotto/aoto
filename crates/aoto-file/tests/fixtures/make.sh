#!/bin/sh
# いまの aoto で、この版の見本 (v<版>-<名前>.aoto) を全部作る。
#
#   AOTO=target/debug/aoto sh crates/aoto-file/tests/fixtures/make.sh <版> [置き場所]
#
# 作業は一時フォルダでして、できたファイルだけを写す (排他のファイルや、書きかけを残さない)。置き場所を省くと、このフォルダ。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
version=$1
to=${2:-$here}
AOTO=$(cd "$(dirname "$AOTO")" && pwd)/$(basename "$AOTO")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for script in "$here"/*.sh; do
  name=$(basename "$script" .sh)
  case "$name" in make | verdicts) continue ;; esac
  AOTO=$AOTO OUT="$work/v$version-$name.aoto" sh "$script"
done
cp "$work"/v"$version"-*.aoto "$to"/
