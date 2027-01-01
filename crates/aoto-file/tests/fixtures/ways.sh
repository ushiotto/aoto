# 値の、CC の別の送り方 (14 ビットの組、回した量) の割り当てが、いまの表にも、履歴 (足す・範囲・送り方を替える・消す・指す先ごと消す。
# Undo・Redo の両方) にも入っている見本。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Bass
a track-add Lead
a mapping-add 1/cc14/7 track_mix/1/volume_db
a mapping-add 1/cc-twos/16/101 device_param/1/4/cutoff_hz
a mapping-set-range 2 4000 200
a mapping-add 1/cc/17 track_mix/1/pan
a mapping-set-source 3 1/cc-sign/17
a mapping-add 1/cc/18 track_mix/2/pan
a mapping-set-source 4 1/cc-offset/18
a mapping-add 1/cc14/0 master_volume
a mapping-remove 5
a track-remove 2
a mapping-set-source 1 1/cc/7
a undo
a undo
