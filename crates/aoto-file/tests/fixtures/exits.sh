# パッドが、出るラックのチェーンを名指しする見本。いまの状態 (効いている名指しと、ラックの前にエフェクトが入って休んでいる名指し) にも、履歴
# (名指す・やめる・チェーンごと消えて戻る、トラックごと消す。Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
kit() {
  a pad-add "$1" 36
  a pad-add "$1" 38
  a pad-add "$1" 42
  a device-insert "$1" 2 drive
  a rack-group "$1" 2 2
  a rack-chain-add "$1" 1
  a rack-chain-add "$1" 1
}
a track-add Kit
a track-add Resting
a track-add Gone
kit 1
kit 2
kit 3
a pad-set-chain 1 1 2
a pad-set-chain 1 2 3
a pad-set-chain 1 3 1
a pad-set-chain 1 3
a pad-set-chain 2 1 2
a device-insert 2 2 gain
a pad-set-chain 3 2 3
a track-remove 3
a rack-chain-remove 1 1 3
a undo
a pad-set-chain 1 3 3
a undo
