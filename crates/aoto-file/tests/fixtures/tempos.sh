# 曲の途中でテンポの変わる曲の見本。変化を置く・替える・動かす・消す、時間を入れる・抜く (変化も動く、消える、頭のテンポになる) 変更が、
# Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Riff
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 36 0 2
a arrange-add 1 1 1:1:0 --length 32
a tempo-set 137.5
a tempo-change-set 3:1:0 90
a tempo-change-set 5:1:0 60.25
a tempo-change-set 7:1:0 200
a tempo-change-set 5:1:0 75
a tempo-change-move 24 8:2:0
a arrange-insert-time 3:1:0 2
a arrange-delete-time 1:1:0 11
a tempo-change-remove 20
a tempo-change-set 40 174
a undo
