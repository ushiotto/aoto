# ノートの頭から始まる LFO の見本。いまの状態にも、履歴 (始まり方を替える・戻す・量・消す・トラックごと消す。Undo・Redo の両方) にも入っている。
# トラックの時計で回る LFO と並んで、同じ値を動かすものもある。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a track-add Gone
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 45 0 2
a note-add 1 1 52 0.5 1.5
a device-set-param 1 1 instrument fm
a lfo-add 1 sine 0.5
a lfo-set-depth 1 1 device_param/1/fm_index 0.25
a lfo-set-start 1 1 note
a lfo-add 1 sample_hold 7hz
a lfo-set-start 1 2 note
a lfo-set-depth 1 2 device_param/1/fm_ratio 0.1
a lfo-set-depth 1 2 device_param/1/an_cutoff_hz -- -0.5
a lfo-add 1 triangle 4
a lfo-set-depth 1 3 device_param/1/fm_index 0.1
a lfo-add 2 square 1
a lfo-set-start 2 1 note
a track-remove 2
a lfo-set-start 1 1 track
a undo
a lfo-set-phase 1 1 0.25
a lfo-remove 1 2
a undo
