#!/bin/sh
# 音の指紋 (crates/aoto-harness/tests/golden/*.txt) と、書き出した音のビットの記録
# (crates/aoto-harness/tests/migrated/bits.txt) を、いまのエンジンの出力で書き直す。
# 意図して音を変えたときだけ実行し、差分をコミットする (何がどう変わったかを PR の「検証」に書く)。
#
#   scripts/update-golden.sh                   この環境のもの
#   scripts/update-golden.sh --from-ci [実行]  ほかの環境のビットの記録を、CI の落ちたジョブのログから (既定は、いまの commit の CI)
#
# 音を足しても変えても、ビットの記録は 2 つの CI のジョブのぶんが要る (linux は test の 4 組のどれか、Intel の Mac は desktop)。
# **両方が終わってから**、1 度だけ --from-ci を実行して push すれば、CI は 1 回の追加で済む。
set -eu
cd "$(dirname "$0")/.."

if [ "${1:-}" = "--from-ci" ]; then
  bits=crates/aoto-harness/tests/migrated/bits.txt
  run=${2:-$(gh run list --workflow CI --commit "$(git rev-parse HEAD)" --limit 1 --json databaseId --jq '.[0].databaseId')}
  log=$(mktemp)
  trap 'rm -f "$log"' EXIT
  if [ -z "$run" ] || ! gh run view "$run" --log-failed >"$log"; then
    echo "error: CI のログを取れませんでした。push して、CI の全部のジョブが終わってから実行してください。" >&2
    exit 1
  fi
  python3 scripts/ci-bits.py "$bits" <"$log"
  cargo test -q -p aoto-harness --test migrated_audio -- --exact every_platform_has_a_record_of_the_same_cases
  git status --short "$bits"
  exit 0
fi

AOTO_UPDATE_GOLDEN=1 cargo test -q -p aoto-harness --test golden_audio -- --exact rendered_audio_matches_the_committed_fingerprints
cargo test -q -p aoto-harness --test golden_audio
# 書き出した音のビットの記録 (この環境の行だけ)。ほかの環境の行は、このあと push して、--from-ci で。
AOTO_RECORD_AUDIO_BITS=1 cargo test -q -p aoto-harness --test migrated_audio -- --exact the_rendered_bits_match_the_record_for_this_platform
cargo test -q -p aoto-harness --test migrated_audio
git status --short crates/aoto-harness/tests/golden crates/aoto-harness/tests/migrated
