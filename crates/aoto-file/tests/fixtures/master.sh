# マスターのデバイスが、いまのチェーンにも、履歴 (足す・消す・動かす・値・バイパス・鍵・鍵のトラックごと消す・割り当て) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Bass
a track-add Kick
a master-set-volume -- -2
a device-insert master 1 limiter
a device-set-param master 1 lim_ceiling_db -- -1
a device-insert master 1 compressor
a device-set-key master 1 2
a device-insert master 2 eq
a device-set-param master 2 eq_bell1_db 3
a device-move master 2 1
a device-set-bypass master 1 true
a mapping-add 1/cc/7 device_param/master/3/lim_ceiling_db
a device-insert master 4 gain
a device-remove master 4
a device-insert 1 2 limiter
a track-remove 2
a undo
a undo
a undo
