# 曲の見本。配置が、いまの状態にも、履歴 (置く・上書きで切る・割る・動かす・別のトラックへ・縮める・延ばす・分ける・消す、曲の上の
# クリップの中身の編集、デバイスと、トラックごと消す。Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a track-add Lead
a audio-track-add Loops
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a note-add 1 1 64 1.5 0.5
a envelope-set 1 1 track_mix/pan 0:-1 2:1
a envelope-set 1 1 device_param/5/gain_db 0:-6
a asset-add loop.wav sha256:abababababababababababababababababababababababababababababababab:192044 1 48000 96000
a clip-set-audio 3 1 1
a arrange-add 1 1 0 --length=16
a arrange-add 1 1 3:1 --length=2.5
a arrange-add 3 1 1.001 --length=12
a arrange-split 3 1 5
a arrange-move 1 3 32
a arrange-trim 1 3 29 36.5
a arrange-move 1 2 4 --to-track=2
a clip-set-length 1 clip:26 3
a note-add 1 clip:26 72 2 0.5
a clip-set 2 1 Answer
a arrange-add 2 1 5 --length=0.5
a clip-clear 3 1
a device-remove 1 5
a arrange-split 1 1 4
a arrange-remove 1 1
a track-remove 2
a undo
a arrange-add 1 1 2 --length=1
a arrange-move 1 1 40
a undo
a undo
