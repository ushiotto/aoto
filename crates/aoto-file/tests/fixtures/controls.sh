# MIDI の割り当てがマクロを指す見本。いまの表にも、履歴 (足す・範囲・消す・マクロごと消す・ラックごと消す。Undo・Redo の両方) にも、
# トラックとマスターのマクロへの割り当てが入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a device-insert master 1 gain
a rack-group 1 2 4
a rack-group master 1 1
a macro-add 1 1 Open
a macro-map 1 1.1 4 cutoff_hz --from 200 --to 8000
a macro-add 1 1 Spare
a macro-add master 1
a mapping-add 1/cc/20/101 macro/1/1.1
a mapping-set-range 1 1 0.25
a mapping-add 1/cc/21 macro/1/1.2
a mapping-add 1/cc/22 macro/master/1.1
a mapping-add 1/cc/20 device_param/1/2/drive_db
a mapping-add 1/cc/23 macro/1/1.1
a mapping-remove 5
a macro-remove 1 1.2
a rack-ungroup master 1
a undo
a mapping-add 1/cc/24 macro/master/1.1
a undo
