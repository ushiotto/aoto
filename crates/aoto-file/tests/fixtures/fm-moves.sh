# FM の比・ずれ・深さを、クリップのエンベロープ・曲の線・LFO で動かす見本。足す・直す・消す段が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Growl
a scene-add One
a clip-set 1 1 Low
a note-add 1 1 36 0 2
a device-set-param 1 1 instrument fm
a envelope-set 1 1 device_param/1/fm_index 0:0:hold 0.5:2 2:40 4:5:hold
a envelope-set 1 1 device_param/1/fm_ratio 0:1 4:3.5
a envelope-set 1 song device_param/1/fm_fine 0:-50 16:50
a envelope-set-point 1 1 device_param/1/fm_index 1:20
a lfo-add 1 sine 4
a lfo-set-depth 1 1 device_param/1/fm_index 0.15
a lfo-set-depth 1 1 device_param/1/fm_fine -- -0.5
a lfo-clear-target 1 1 device_param/1/fm_fine
a envelope-clear 1 1 device_param/1/fm_ratio
a device-set-param 1 1 instrument saw
a undo
a envelope-clear 1 song device_param/1/fm_fine
a lfo-remove 1 1
a undo
a undo
