# ウェーブテーブルの音源を使う見本。選ぶ・設定を変える・線と LFO で動かす・別の音源に替える・トラックごと消す変更が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Teeth
a track-add Sweep
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 48 0 0.5
a clip-set 2 1 Low
a note-add 2 1 36 0 2
a device-set-param 1 1 instrument wavetable
a device-set-param 1 1 wt_table comb
a device-set-param 1 1 wt_warp 0.4
a envelope-set 1 1 device_param/1/wt_position 0:0 4:1
a lfo-add 1 sine 4
a lfo-set-depth 1 1 device_param/1/wt_warp 0.3
a device-set-param 2 1 instrument wavetable
a device-set-param 2 1 wt_table sync
a device-set-param 2 1 wt_position 0.8
a device-set-param 2 1 wt_amount -0.75
a device-set-param 2 1 wt_attack_ms 20
a device-set-param 2 1 wt_decay_ms 900
a device-set-param 2 1 wt_sustain 0.25
a track-remove 2
a undo
a device-set-param 1 1 instrument fm
a device-set-param 1 1 instrument wavetable
a device-set-param 1 1 wt_table static
a undo
