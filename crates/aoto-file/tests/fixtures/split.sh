# 分けた配置の見本。右のノートが持つもとの名前が、いまの状態にも、履歴 (分ける・右をさらに分ける・上書きで割る・左を消す・右を動かす・
# 右のノートを直す・足す・トラックの複製・トラックごと消す。Undo・Redo の両方) にも入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Hats
a device-set-param 1 1 instrument hat
a scene-add One
a clip-set 1 1 Ticks
a note-add 1 1 60 0 0.25
a note-add 1 1 62 1.5 0.25
a arrange-add 1 1 0 --length=24
a arrange-split 1 1 8
a arrange-split 1 2 16
a arrange-add 1 1 18 --length=2
a arrange-remove 1 1
a track-duplicate 1
a arrange-move 1 1 40
a note-move 1 clip:17 1 64 0.5
a note-add 1 clip:17 70 3 0.25
a arrange-split 2 1 10
a arrange-remove 2 1
a track-remove 2
a undo
a arrange-split 1 1 17
a undo
