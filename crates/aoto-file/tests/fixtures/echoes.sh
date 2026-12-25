# ディレイとリバーブが、いまのチェーンにも、履歴 (足す・消す・値・バイパス・トラックごと消す) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Bass
a track-add Lead
a return-add Room
a device-insert 1 2 delay
a device-set-param 1 2 delay_sync 1/8d
a device-set-param 1 2 delay_mode ping_pong
a device-set-param 1 2 delay_offset_ms -- -7.5
a device-set-param 1 2 delay_feedback 1.1
a device-set-param 1 2 delay_low_cut_hz 250
a device-set-param 1 2 delay_mix 0.5
a device-insert 3 1 reverb
a device-set-param 3 1 reverb_size 0.75
a device-set-param 3 1 reverb_decay_s 6
a device-set-param 3 1 reverb_pre_delay_ms 30
a device-set-param 3 1 reverb_mix 1
a device-set-bypass 3 1 true
a send-set 1 3 -- -6
a device-insert 2 6 reverb
a device-insert 2 3 delay
a device-remove 2 3
a track-remove 2
a device-move 1 2 4
a undo
a undo
