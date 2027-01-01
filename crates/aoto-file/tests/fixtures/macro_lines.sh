# マクロを動かす線の見本。クリップ・曲・マスターのマクロの線を、書く・点を足す・動かす・消す、マクロごと・ラックごと消す、ほどいて先ごとの線に
# 書き出す、チェーンごと・トラックごと写す変更が、Undo と Redo に入っている。コントローラーの割り当ての先のマクロ (前からある) もある。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Riff
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 36 0 2
a device-insert 1 2 saturator
a device-insert 1 3 reverb
a rack-group 1 2 3
a macro-add 1 1 Push
a macro-map 1 1.1 2 sat_drive_db --from 0 --to 12
a macro-map 1 1.1 3 reverb_mix --from 0.8 --to 0.1
a envelope-set 1 1 macro/1.1 0:0:0.5 2:1:-0.75 4:0.25
a envelope-set 1 song macro/1.1 0:1 8:0:hold 16:0.5
a envelope-set-point 1 1 macro/1.1 3:0.5:linear
a envelope-move-point 1 song macro/1.1 2 9 0.25
a envelope-remove-point 1 1 macro/1.1 2
a mapping-add 1/cc/20 macro/1/1.1
a device-insert master 1 limiter
a rack-group master 1 1
a macro-add master 1 Loud
a macro-map master 1.1 1 lim_input_db --from 0 --to 6
a envelope-set master song macro/1.1 0:0 32:1
a track-duplicate 1
a rack-chain-duplicate 1 1 1
a macro-remove 2 1.1
a undo
a rack-remove 2 1
a undo
a rack-ungroup 2 1
a envelope-clear 1 song macro/1.1
a track-remove 2
a undo
a undo
