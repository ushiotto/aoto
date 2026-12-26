# スケールとコードとアルペジエーターが、いまのチェーンにも、履歴 (足す・消す・値・動かす・バイパス・トラックごと消す) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Bass
a track-add Lead
a device-insert 1 1 arpeggiator
a device-set-param 1 1 arp_rate 1/16t
a device-set-param 1 1 arp_style random
a device-set-param 1 1 arp_seed 42
a device-set-param 1 1 arp_hold enabled
a device-insert 1 1 chord
a device-set-param 1 1 chord1 3
a device-set-param 1 1 chord2 7
a device-set-param 1 1 chord2_vel 0.6
a device-insert 1 1 scale
a device-set-param 1 1 scale_root "f#"
a device-set-param 1 1 scale_type minor
a device-set-param 1 1 scale_outside drop
a device-set-param 1 1 scale_transpose -- -12
a device-move 1 1 2
a device-set-bypass 1 3 true
a clip-set 1 1 Riff
a note-add 1 1 45 0 1.5 100
a device-insert 2 1 chord
a device-insert 2 2 arpeggiator
a device-remove 2 1
a track-add Ghost
a device-insert 3 1 scale
a device-insert 3 2 chord
a device-insert 3 3 arpeggiator
a track-remove 3
a device-insert 2 1 scale
a undo
a undo
a undo
a undo
