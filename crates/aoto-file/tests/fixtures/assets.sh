#!/bin/sh
# 版 10 の見本 `assets` を作る。音声ファイルの参照と、その 3 種類の変更 (足す・替える・消す) が、Undo と Redo の両方に入る。
# 参照だけを書くので、音声ファイルはいらない (見本を開くと、どれも missing)。
#   AOTO=target/debug/aoto OUT=/tmp/v10-assets.aoto sh crates/aoto-file/tests/fixtures/assets.sh
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
digest() { printf "%064d" "$1"; }
a track-add Kick
a asset-add kick.wav "sha256:$(digest 1):4844" 1 48000 2400
a asset-add "808 ベース.wav" "sha256:$(digest 2):529244" 2 44100 132300
a asset-add hat.wav "sha256:$(digest 3):1068" 1 96000 256
a asset-replace 1 "kick 2.wav" "sha256:$(digest 4):9644" 1 48000 4800
a asset-remove 3
a asset-add snare.wav "sha256:$(digest 5):2444" 1 48000 1200
a asset-replace 2 bass.wav "sha256:$(digest 6):264644" 1 44100 132300
a asset-remove 1
a undo
a undo
a undo
