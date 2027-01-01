# まるごとバイパスしたラックの見本。トラックとマスターのラックを切る・戻す、切ったまま中のデバイスを動かす・複製する・ラックごと消す、
# トラックごと写す・消す変更が、Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Riff
a device-insert 1 2 saturator
a device-insert 1 3 reverb
a rack-group 1 2 3
a rack-chain-add 1 1 Dry
a rack-chain-set-gain 1 1 2 -6
a macro-add 1 1 Push
a rack-set-bypass 1 1 true
a device-set-bypass 1 2 true
a rack-chain-set-mute 1 1 2 false
a rack-chain-duplicate 1 1 1
a track-duplicate 1
a track-remove 2
a device-insert master 1 limiter
a rack-group master 1 1
a rack-set-bypass master 1 true
a rack-set-bypass master 1 false
a rack-set-bypass master 1 true
a device-insert 1 2 eq
a rack-group 1 2 2
a rack-set-bypass 1 1 true
a rack-remove 1 1
a rack-set-bypass 1 1 false
a undo
a undo
