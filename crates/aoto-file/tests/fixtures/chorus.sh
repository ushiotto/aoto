# コーラスが、いまのチェーンにも、履歴 (足す・消す・値・バイパス・動かす・トラックごと消す) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Pad
a track-add Lead
a return-add Wide
a device-insert 1 2 chorus
a device-set-param 1 2 chorus_rate_hz 0.35
a device-set-param 1 2 chorus_depth_ms 3.5
a device-set-param 1 2 chorus_voices 4
a device-set-param 1 2 chorus_spread 0.75
a device-set-param 1 2 chorus_dry_below_hz 90
a device-set-param 1 2 chorus_mix 0.4
a device-insert 3 1 chorus
a device-set-param 3 1 chorus_dry_below_hz 0
a device-set-param 3 1 chorus_mix 1
a device-set-bypass 3 1 true
a send-set 1 3 -- -6
a device-insert 2 6 chorus
a device-insert 2 3 chorus
a device-remove 2 3
a track-remove 2
a device-move 1 2 4
a undo
a undo
