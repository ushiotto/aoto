# MIDI の割り当てが、いまの表にも、履歴 (足す・範囲・出どころ・消す・指す先ごと消す。Undo・Redo の両方) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a scene-add Main
a track-add Bass
a track-add Lead
a return-add Room
a send-set 1 3 -- -6
a clip-set 1 1 Riff
a mapping-add 1/cc/74/101 device_param/1/4/cutoff_hz
a mapping-set-range 1 200 4000
a mapping-add 1/cc/7 track_mix/1/volume_db
a mapping-add 1/cc/10 track_mix/2/pan
a mapping-set-range 3 -- 1 -1
a mapping-add 1/cc/91 send_level/1/3
a mapping-add 1/cc/7 master_volume
a mapping-add 10/note/36 clip_launch/1/1
a mapping-add 10/note/40 scene_launch/2
a mapping-add 10/note/44 track_stop/1
a mapping-add 1/cc/64 play_stop
a mapping-add 10/note/48 track_mute/2
a mapping-set-source 10 10/note/49/101
a mapping-remove 9
a device-remove 1 4
a track-remove 2
a undo
