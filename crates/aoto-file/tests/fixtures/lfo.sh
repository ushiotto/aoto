# トラックの LFO の見本。いまの状態にも、履歴 (足す・形・速さ・ずれ・種・量・先をやめる・消す、先のデバイス・センドごと消す。
# Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a return-add Space
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a send-set 1 2 -- -12
a lfo-add 1 sine 4
a lfo-set-shape 1 1 triangle
a lfo-set-phase 1 1 0.25
a lfo-set-depth 1 1 device_param/4/cutoff_hz 0.2
a lfo-set-depth 1 1 track_mix/pan -- -0.5
a lfo-add 1 square 2
a lfo-set-rate 1 2 0.5hz
a lfo-set-shape 1 2 sample_hold
a lfo-set-seed 1 2 12345
a lfo-set-depth 1 2 send_level/2 0.125
a lfo-add 2 saw_up 0.25
a lfo-set-depth 2 1 track_mix/volume_db 0.1
a device-insert 1 3 eq
a lfo-set-depth 1 2 device_param/3/eq_bell1_hz 0.3
a device-remove 1 3
a send-remove 1 2
a undo
a lfo-clear-target 1 1 track_mix/pan
a lfo-remove 1 1
a undo
a undo
