# オーディオクリップの見本。置く・区間・始まり・ループ・値・消す・トラックごと消す変更が、Undo と Redo に入っている。
# 音声ファイルは参照だけ (開くと、どのファイルもない)。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
sha() { printf "sha256:%064d:%d" "$1" "$2"; }
a track-add Keys
a scene-add One
a scene-add Two
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a asset-add break.wav "$(sha 1 384044)" 2 48000 48000
a asset-add vinyl.wav "$(sha 2 176444)" 1 44100 44100
a audio-track-add Loops
a clip-set-audio 2 1 1 Break
a clip-set-region 2 1 100 40000
a clip-set-start 2 1 2000
a clip-set-loop 2 1 2000 26000
a clip-set-loop-enabled 2 1 true
a clip-set-sound 2 1 gain_db -- -4.5
a clip-set-sound 2 1 transpose -- -12
a clip-set-sound 2 1 fine 12.5
a clip-set-sound 2 1 fade_in_ms 3.5
a clip-set-sound 2 1 fade_out_ms 120
a clip-set-sound 2 1 loop_fade_ms 25
a clip-set-length 2 1 8
a clip-set-launch-mode 2 1 toggle
a clip-set-audio 2 2 2
a clip-clear 2 2
a clip-set-audio 2 2 1
a audio-track-add Spare
a clip-set-audio 3 1 2 Dust
a clip-set-sound 3 1 transpose 7
a track-remove 3
a clip-set-loop-enabled 2 1 false
a clip-clear 2 1
a undo
a undo
