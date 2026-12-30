# FM の音源を使う見本。選ぶ・設定を変える・別の音源に替える・トラックごと消す変更が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Bell
a track-add Growl
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a clip-set 2 1 Low
a note-add 2 1 36 0 2
a device-set-param 1 1 instrument fm
a device-set-param 1 1 fm_ratio 3.5
a device-set-param 1 1 fm_index 8
a device-set-param 1 1 fm_sustain 0
a device-set-param 1 1 fm_decay_ms 800
a device-set-param 1 1 smp_release_ms 400
a device-set-param 2 1 instrument fm
a device-set-param 2 1 fm_shape square
a device-set-param 2 1 fm_index 40
a device-set-param 2 1 fm_fine -7.5
a device-set-param 2 1 fm_attack_ms 120
a track-remove 2
a undo
a device-set-param 1 1 instrument kick
a device-set-param 1 1 instrument fm
a device-set-param 1 1 fm_index 0
a undo
