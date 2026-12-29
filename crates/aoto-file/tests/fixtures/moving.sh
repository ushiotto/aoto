# マスターの、曲の時間の線の見本。いまの状態 (音量とデバイス) にも、履歴 (置く・丸ごと替える・点を足す・動かす・消す・線を消す、先のデバイスごと消す。
# Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 60 0 0.5
a arrange-add 1 1 0 --length 16
a device-insert master 1 filter
a device-insert master 2 gain
a envelope-set 1 song track_mix/volume_db 0:-12 8:0
a envelope-set master song track_mix/volume_db 0:-60 16:0 2000:-6:hold
a envelope-set master song device_param/1/cutoff_hz 0:200 32:9000
a envelope-set master song device_param/2/gain_db 0:-6 4:0
a envelope-set-point master song track_mix/volume_db 8:-12
a envelope-move-point master song track_mix/volume_db 2 9.5 -- -9.5
a envelope-remove-point master song track_mix/volume_db 3
a envelope-set master song device_param/1/filter 0:lowpass:hold 2:highpass:hold
a envelope-clear master song device_param/1/filter
a device-remove master 2
a undo
a envelope-set master song device_param/2/gain_db 0:-6 4:0 8:3
a device-remove master 2
a undo
a undo
