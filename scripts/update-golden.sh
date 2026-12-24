#!/bin/sh
# 音の指紋 (crates/aoto-harness/tests/golden/*.txt) を、いまのエンジンの出力で書き直す。
# 意図して音を変えたときだけ実行し、差分をコミットする (何がどう変わったかを PR の「検証」に書く)。
set -eu
cd "$(dirname "$0")/.."
AOTO_UPDATE_GOLDEN=1 cargo test -q -p aoto-harness --test golden_audio rendered_audio
cargo test -q -p aoto-harness --test golden_audio
git status --short crates/aoto-harness/tests/golden
