#!/bin/sh
# 音の指紋 (crates/aoto-harness/tests/golden/*.txt) と、書き出した音のビットの記録
# (crates/aoto-harness/tests/migrated/bits.txt) を、いまのエンジンの出力で書き直す。
# 意図して音を変えたときだけ実行し、差分をコミットする (何がどう変わったかを PR の「検証」に書く)。
set -eu
cd "$(dirname "$0")/.."
AOTO_UPDATE_GOLDEN=1 cargo test -q -p aoto-harness --test golden_audio -- --exact rendered_audio_matches_the_committed_fingerprints
cargo test -q -p aoto-harness --test golden_audio
# 書き出した音のビットの記録 (この環境の行だけ)。ほかの環境の行は、CI の落ちたジョブのログから写す
# (crates/aoto-harness/tests/migrated_audio.rs の先頭)。
AOTO_RECORD_AUDIO_BITS=1 cargo test -q -p aoto-harness --test migrated_audio -- --exact the_rendered_bits_match_the_record_for_this_platform
cargo test -q -p aoto-harness --test migrated_audio
git status --short crates/aoto-harness/tests/golden crates/aoto-harness/tests/migrated
