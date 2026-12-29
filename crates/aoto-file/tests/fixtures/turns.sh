# マクロを回した見本。履歴 (位置だけ、先と一緒、続けて回してまとまった段、表を変えた段をはさんだもの。Undo・Redo の両方) に、
# トラックとマスターのマクロが入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Keys
a device-insert master 1 gain
a rack-group 1 2 4
a rack-group master 1 1
a macro-add 1 1 Open
a macro-map 1 1.1 4 cutoff_hz --from 200 --to 8000
a macro-map 1 1.1 2 drive_db --from 12 --to 0
a macro-add 1 1 Spare
a macro-add master 1
a macro-map master 1.1 1 gain_db --from=-12 --to 0
a macro-set 1 1.1 0.25
a macro-set 1 1.2 0.5
a --gesture turn macro-set 1 1.1 0.5
a --gesture turn macro-set 1 1.1 0.75
a rack-chain-set-gain 1 1 1 -3
a macro-set master 1.1 0.5
a macro-set 1 1.1 1
a macro-set 1 1.2 0.125
a undo
a undo
