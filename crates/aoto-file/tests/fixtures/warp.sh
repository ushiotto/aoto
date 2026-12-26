# ワープの見本。いまのクリップにも、Undo と Redo にも (テンポを決める・小節から決める・倍と半分・マーカーを足す・動かす・消す・切る・
# トラックごと消す) 入っている。音声ファイルは参照だけ (開くと、どのファイルもない)。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
sha() { printf "sha256:%064d:%d" "$1" "$2"; }
a track-add Keys
a scene-add One
a scene-add Two
a tempo-set 124
a asset-add break.wav "$(sha 1 768044)" 2 48000 192000
a audio-track-add Loops
a clip-set-audio 2 1 1 Break
a clip-set-warp-bars 2 1 2
a warp-marker-add 2 1 96000
a warp-marker-move 2 1 2 96500 4.125
a warp-marker-add 2 1 48000 2.0625
a clip-scale-warp 2 1 double
a clip-scale-warp 2 1 halve
a clip-set-audio 2 2 1 Slow
a clip-set-warp-tempo 2 2 87.5
a clip-set-warp 2 2 false
a audio-track-add Spare
a clip-set-audio 3 1 1 Gone
a clip-set-warp-tempo 3 1 100
a track-remove 3
a warp-marker-remove 2 1 2
a clip-set-warp-tempo 2 1 118.25
a undo
a undo
