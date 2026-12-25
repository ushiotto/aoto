# コンプレッサーとリミッターと鍵が、いまのチェーンにも、履歴 (足す・消す・値・鍵・鍵のトラックごと消す) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a scene-add Intro
a track-add Bass
a track-add Kick
a track-add Lead
a group-add Drums
a device-insert 1 2 compressor
a device-set-param 1 2 comp_threshold_db -- -30
a device-set-param 1 2 comp_ratio 8
a device-set-param 1 2 comp_detector rms
a device-set-param 1 2 comp_key_low_cut enabled
a device-set-param 1 2 comp_key_low_cut_hz 60
a device-set-key 1 2 3
a device-set-key 1 2 2
a device-insert 1 3 limiter
a device-set-param 1 3 lim_ceiling_db -- -0.5
a device-insert 4 1 compressor
a device-set-key 4 1 3
a device-insert 2 3 compressor
a device-insert 2 4 limiter
a device-set-key 2 3 3
a device-set-key 2 3
a device-remove 2 4
a track-add Ghost
a device-insert 5 2 compressor
a device-insert 5 2 limiter
a device-remove 5 2
a device-set-key 5 2 1
a track-remove 5
a device-set-key 1 2 3
a undo
a undo
a undo
