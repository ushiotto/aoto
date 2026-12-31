# マスターの LFO の見本。いまの状態 (音量とデバイス) にも、履歴 (足す・形・速さ・ずれ・種・量・先をやめる・消す、先のデバイスごと消す。
# Undo・Redo の両方) にも入っている。曲の線と同じ値を動かすものもある。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a device-insert master 1 filter
a device-insert master 2 gain
a envelope-set master song track_mix/volume_db 0:-12 8:0
a lfo-add 1 sine 4
a lfo-set-depth 1 1 track_mix/pan 0.5
a lfo-add master sine 4
a lfo-set-shape master 1 triangle
a lfo-set-phase master 1 0.25
a lfo-set-depth master 1 track_mix/volume_db -- -0.1
a lfo-set-depth master 1 device_param/1/cutoff_hz 0.2
a lfo-add master square 2
a lfo-set-rate master 2 0.5hz
a lfo-set-shape master 2 sample_hold
a lfo-set-seed master 2 12345
a lfo-set-depth master 2 device_param/2/gain_db 0.125
a device-remove master 2
a undo
a lfo-set-depth master 2 device_param/1/cutoff_hz 0.05
a lfo-clear-target master 2 device_param/1/cutoff_hz
a lfo-remove master 1
a device-remove master 2
a undo
a undo
