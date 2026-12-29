# 曲の時間の線の見本。いまの状態 (トラック・リターン・グループ) にも、履歴 (置く・丸ごと替える・点を足す・動かす・消す・線を消す、先のデバイス・
# センド・トラックごと消す。Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a track-add Bass
a return-add Space
a group-add Bus
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a arrange-add 1 1 0 --length 16
a send-set 1 3 -- -12
a envelope-set 1 1 track_mix/pan 0:-1 6:1
a envelope-set 1 song track_mix/volume_db 0:-60 16:0 2000:-6:hold
a envelope-set 1 song send_level/3 0:-70 4:0
a envelope-set 2 song track_mix/pan 0:0
a envelope-set 3 song track_mix/volume_db 0:-6 8:0
a envelope-set 4 song track_mix/pan 0:-1 8:1
a envelope-set 1 song device_param/4/filter 0:lowpass:hold 2:highpass:hold
a envelope-set-point 1 song track_mix/volume_db 8:-12
a envelope-move-point 1 song track_mix/volume_db 2 9.5 -- -9.5
a envelope-remove-point 1 song track_mix/volume_db 3
a envelope-set 4 song track_mix/pan 0:-1 4:0.5 8:1
a envelope-clear 3 song track_mix/volume_db
a undo
a device-insert 1 3 eq
a envelope-set 1 song device_param/3/eq_bell1_hz 0:100 400:9000
a device-remove 1 3
a send-remove 1 3
a undo
a track-remove 2
a undo
a undo
