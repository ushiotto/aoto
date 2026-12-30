# アナログの音源を使う見本。選ぶ・設定を変える・線と LFO で動かす・別の音源に替える・トラックごと消す変更が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Bass
a track-add Stab
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 36 0 0.5
a clip-set 2 1 High
a note-add 2 1 60 0 2
a device-set-param 1 1 instrument analog
a device-set-param 1 1 an_wave1 pulse
a device-set-param 1 1 an_filter ladder
a device-set-param 1 1 an_resonance 0.7
a device-set-param 1 1 an_drive_db 18
a envelope-set 1 1 device_param/1/an_cutoff_hz 0:200 4:4000
a lfo-add 1 sine 4
a lfo-set-depth 1 1 device_param/1/an_width 0.3
a device-set-param 2 1 instrument analog
a device-set-param 2 1 an_wave2 triangle
a device-set-param 2 1 an_level2 0.6
a device-set-param 2 1 an_semi2 -12
a device-set-param 2 1 an_fine2 -9
a device-set-param 2 1 an_sub 0.5
a device-set-param 2 1 an_noise 0.1
a device-set-param 2 1 an_track 0.5
a device-set-param 2 1 an_amount 36
a device-set-param 2 1 an_attack_ms 20
a device-set-param 2 1 an_decay_ms 900
a device-set-param 2 1 an_sustain 0.25
a track-remove 2
a undo
a device-set-param 1 1 instrument fm
a device-set-param 1 1 instrument analog
a device-set-param 1 1 an_filter hp12
a undo
