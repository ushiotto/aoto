# クリップのエンベロープの見本。いまの状態にも、履歴 (置く・点を足す・動かす・消す・丸ごと消す、先のデバイス・センド・トラックごと消す、
# 別のトラックへ写して置いてくる。Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a track-add Bass
a return-add Space
a scene-add One
a scene-add Two
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a send-set 1 3 -- -12
a envelope-set 1 1 device_param/4/cutoff_hz 0:200 2.5:8000 3:400:hold
a envelope-set 1 1 device_param/4/filter 0:lowpass:hold 2:highpass:hold
a envelope-set 1 1 track_mix/pan 0:-1 6:1
a envelope-set 1 1 send_level/3 0:-70 4:0
a envelope-set-point 1 1 track_mix/volume_db 1:-6
a envelope-set-point 1 1 track_mix/volume_db 0:0:hold
a envelope-move-point 1 1 track_mix/volume_db 2 1.5 -- -9.5
a envelope-remove-point 1 1 device_param/4/cutoff_hz 2
a clip-set-length 1 1 5
a clip-duplicate 1 1
a envelope-clear 1 2 track_mix/pan
a clip-copy 1 1 2 1
a device-insert 1 3 eq
a envelope-set 1 1 device_param/3/eq_bell1_hz 0:100 4:9000
a device-remove 1 3
a send-remove 1 3
a undo
a clip-clear 1 2
a track-remove 2
a undo
a undo
