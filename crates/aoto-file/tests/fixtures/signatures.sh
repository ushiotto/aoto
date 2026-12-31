# 曲の途中で拍子の変わる曲の見本。変化を置く・替える・動かす・消す、時間を入れる・抜く (変化も動く、消える、頭の拍子になる) 変更が、
# Undo と Redo に入っている。
set -e
a() { "$AOTO" --project "$OUT" "$@" >/dev/null; }
a track-add Riff
a scene-add One
a clip-set 1 1 Riff
a note-add 1 1 36 0 2
a arrange-add 1 1 1:1:0 --length 32
a time-signature-set 3 4
a signature-change-set 3:1:0 7 8
a signature-change-set 5:1:0 4 4
a signature-change-set 7:1:0 5 16
a signature-change-set 5:1:0 2 4
a signature-change-move 21 8:2:0
a arrange-insert-time 3:1:0 2
a arrange-delete-time 1:1:0 9
a signature-change-remove 13
a undo
a signature-change-set 40 6 8
a undo
